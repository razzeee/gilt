use super::{Compilation, Token, parse_linked, tokenize};
use crate::{baseline::hash, engine, native, syntax};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Dependency {
    name: String,
    path: PathBuf,
}

#[derive(Deserialize, Serialize)]
struct Export {
    module: String,
    symbols: Vec<String>,
}

#[derive(Deserialize, Serialize)]
struct Package {
    name: String,
    version: String,
    exports: Vec<Export>,
}

#[derive(Deserialize)]
struct Manifest {
    edition: u8,
    sources: Vec<PathBuf>,
    package: Option<Package>,
    #[serde(default)]
    dependencies: Vec<Dependency>,
    #[serde(default)]
    trusted_native: BTreeMap<String, String>,
    native: Option<super::binding::Declaration>,
}

fn identifier(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && text.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

fn package_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.split('-').all(|word| {
            !word.is_empty()
                && word
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

fn module_name(module: &str) -> bool {
    module.split('/').all(|s| {
        !s.is_empty()
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    })
}

#[derive(Default)]
struct Graph {
    trusted_native: BTreeMap<String, String>,
    binding: Option<super::NativeLibrary>,
    active: BTreeSet<PathBuf>,
    roots: BTreeMap<String, PathBuf>,
    packages: BTreeMap<String, Value>,
    exports: Imports,
    program: syntax::Program,
    linked: String,
    modules: Vec<String>,
    locations: Vec<Location>,
    blocks: Vec<RuntimeBlock>,
}

#[derive(Clone, Copy)]
enum Symbol {
    Function(usize),
    Block(usize),
}

type Imports = BTreeMap<String, Symbol>;

struct RuntimeBlock {
    native: bool,
    params: Vec<String>,
    body: String,
    start: usize,
    imports: Imports,
    services: Vec<String>,
    path: String,
}

impl Graph {
    fn visit(
        &mut self,
        root: &Path,
        expected: Option<&str>,
    ) -> Result<(Value, Vec<Dependency>), String> {
        if self.active.len() >= 64 {
            return Err("dependency depth exceeds 64".into());
        }
        if !self.active.insert(root.to_owned()) {
            return Err("dependency cycle".into());
        }
        let text =
            fs::read_to_string(root.join("gilt.json")).map_err(|e| format!("gilt.json: {e}"))?;
        let manifest: Manifest =
            serde_json::from_str(&text).map_err(|e| format!("gilt.json: {e}"))?;
        if manifest.edition != 1 || manifest.sources.is_empty() {
            return Err("gilt.json: expected edition 1 and nonempty sources".into());
        }
        if let Some(name) = expected
            && manifest.package.as_ref().map(|p| p.name.as_str()) != Some(name)
        {
            return Err(format!("gilt.json package.name: expected `{name}`"));
        }
        if expected.is_none() {
            self.trusted_native = manifest.trusted_native;
            if let Some(package) = &manifest.package {
                self.roots.insert(package.name.clone(), root.to_owned());
            }
        }
        let digest = hash(text);
        let mut node = json!({"manifest_sha256":digest,"dependencies":manifest.dependencies,"package":manifest.package});
        if let Some(declaration) = &manifest.native {
            let name = expected.ok_or("gilt.json: native bindings require a dependency package")?;
            if self.trusted_native.get(name) != Some(&digest) {
                return Err(format!(
                    "gilt.json: expected trusted_native approval for `{name}` and its manifest SHA-256"
                ));
            }
            if self.binding.is_some() {
                return Err("only one native library is supported per program".into());
            }
            self.binding = Some(declaration.load(root)?);
            node["native"] = declaration.evidence();
        }
        let mut names = BTreeSet::new();
        for (i, d) in manifest.dependencies.iter().enumerate() {
            let name = &d.name;
            let label = format!("gilt.json dependencies[{i}] {name} ({})", d.path.display());
            if !package_name(name)
                || name == "std"
                || d.path.is_absolute()
                || d.path.as_os_str().is_empty()
            {
                return Err(format!(
                    "{label}: expected a dependency name and relative path"
                ));
            }
            if !names.insert(name) {
                return Err(format!("{label}: duplicate dependency"));
            }
            let path = root
                .join(&d.path)
                .canonicalize()
                .map_err(|e| format!("{label}: {e}"))?;
            if self.active.contains(&path) {
                return Err(format!("{label}: dependency cycle"));
            }
            if let Some(old) = self.roots.get(name) {
                if *old != path {
                    return Err(format!("{label}: duplicate package name"));
                }
                continue;
            }
            self.roots.insert(name.clone(), path.clone());
            let (node, _) = self
                .visit(&path, Some(name))
                .map_err(|e| format!("{label} -> {e}"))?;
            self.packages.insert(name.clone(), node);
        }
        if let (Some(name), Some(package)) = (expected, &manifest.package) {
            if package.exports.is_empty() {
                return Err("gilt.json package.exports: expected at least one module".into());
            }
            if package.version.split('.').count() != 3
                || !package.version.split('.').all(|s| {
                    !s.is_empty()
                        && (s == "0" || !s.starts_with('0'))
                        && s.bytes().all(|c| c.is_ascii_digit())
                })
            {
                return Err("gilt.json package.version: expected MAJOR.MINOR.PATCH".into());
            }
            let mut modules = BTreeMap::new();
            for export in &package.exports {
                let module = &export.module;
                let label = format!("gilt.json package.exports {module}");
                if !module_name(module) || modules.contains_key(module) || export.symbols.is_empty()
                {
                    return Err(format!("{label}: invalid or duplicate module export"));
                }
                let mut files = Vec::new();
                for dir in &manifest.sources {
                    crate::validate_source_path(dir)?;
                    if dir.is_absolute() {
                        return Err(format!("{label}: expected a relative source root"));
                    }
                    let file = if dir.file_stem() == Some(module.as_ref())
                        && dir.extension().is_some_and(|ext| ext == "gilt")
                    {
                        dir.clone()
                    } else {
                        dir.join(format!("{module}.gilt"))
                    };
                    let legacy = root.join(&file).with_extension("proof");
                    if legacy.is_file() {
                        crate::validate_source_path(&legacy)
                            .map_err(|e| format!("{label}: {e}"))?;
                    }
                    if root.join(&file).is_file() {
                        files.push(file);
                    }
                }
                let [file] = files.as_slice() else {
                    return Err(format!(
                        "{label}: expected exactly one source for {module}.gilt in {:?}",
                        manifest.sources
                    ));
                };
                let path = root
                    .join(file)
                    .canonicalize()
                    .map_err(|e| format!("{label}: {e}"))?;
                if !path.starts_with(root) {
                    return Err(format!("{label}: source escapes package"));
                }
                let source = fs::read_to_string(path).map_err(|e| format!("{label}: {e}"))?;
                let info = self
                    .module(
                        &source,
                        &manifest.dependencies,
                        &format!("{name}.{module}"),
                        export,
                        manifest.native.is_some(),
                    )
                    .map_err(|e| format!("{label} -> {}: {e}", file.display()))?;
                modules.insert(
                    module,
                    json!({"file":file,"source_sha256":hash(source),"interface":info}),
                );
            }
            node["modules"] = json!(modules);
        }
        self.active.remove(root);
        Ok((node, manifest.dependencies))
    }

    fn imports(
        &self,
        tokens: &mut &[Token<'_>],
        deps: &[Dependency],
    ) -> Result<(Imports, Vec<String>), String> {
        let mut imports = Imports::new();
        let mut paths = Vec::new();
        while tokens.first().is_some_and(|t| t.text == "import") {
            let at = tokens[0].start;
            let invalid = || format!("at byte {at}: expected import package.module.symbol;");
            let end = tokens
                .iter()
                .position(|t| t.text == ";")
                .ok_or_else(invalid)?;
            if tokens[1..end]
                .windows(2)
                .any(|p| identifier(p[0].text) && identifier(p[1].text))
            {
                return Err(invalid());
            }
            let path = tokens[1..end].iter().map(|t| t.text).collect::<String>();
            let (name, rest) = path.split_once('.').ok_or_else(invalid)?;
            let (module, symbol) = rest.split_once('.').ok_or_else(invalid)?;
            if !package_name(name) || !module_name(module) || !identifier(symbol) {
                return Err(invalid());
            }
            let label = format!("import {path} at byte {at}");
            if name == "std" {
                if super::service_path(symbol) != Some(path.as_str()) {
                    return Err(format!("{label}: unknown runtime service"));
                }
            } else {
                if !deps.iter().any(|d| d.name == name) {
                    return Err(format!("{label}: undeclared dependency `{name}`"));
                }
                let id = self
                    .exports
                    .get(&path)
                    .ok_or_else(|| format!("{label}: private or missing export"))?;
                if imports.insert(symbol.into(), *id).is_some() {
                    return Err(format!("{label}: duplicate import `{symbol}`"));
                }
            }
            if paths.contains(&path) {
                return Err(format!("{label}: duplicate import"));
            }
            paths.push(path);
            *tokens = &tokens[end + 1..];
        }
        Ok((imports, paths))
    }

    fn module(
        &mut self,
        source: &str,
        deps: &[Dependency],
        prefix: &str,
        export: &Export,
        native: bool,
    ) -> Result<Value, String> {
        let render = |d: crate::Diagnostic| format!("{}: {}", d.location(source), d.message);
        let all = tokenize(source, false, true).map_err(render)?;
        let mut tokens = all.as_slice();
        let (mut names, paths) = self.imports(&mut tokens, deps)?;
        if tokens[0].text == "runtime" {
            let mut public = BTreeMap::new();
            while tokens[0].text == "runtime" {
                let name = tokens[1].text;
                if !identifier(name)
                    || !export.symbols.iter().any(|s| s == name)
                    || public.contains_key(name)
                {
                    return Err(format!(
                        "invalid, duplicate or unexported runtime block `{name}`"
                    ));
                }
                let mut i = 2;
                let params =
                    arguments(tokens, &mut i).map_err(|e| format!("runtime {name}: {e}"))?;
                if tokens[i].text != "{" {
                    return Err(format!("runtime {name}: expected body"));
                }
                let mut depth = 1;
                let start = i + 1;
                while depth > 0 {
                    i += 1;
                    match tokens[i].text {
                        "{" => depth += 1,
                        "}" => depth -= 1,
                        "" => return Err(format!("runtime {name}: missing closing brace")),
                        "return" | "import" | "fn" => {
                            return Err(format!(
                                "runtime {name}: unsupported `{}`",
                                tokens[i].text
                            ));
                        }
                        _ => {}
                    }
                }
                let start = tokens[start].start;
                let body = source[start..tokens[i].start].to_owned();
                let path = format!("{prefix}.{name}");
                public.insert(name, params.clone());
                self.exports
                    .insert(path.clone(), Symbol::Block(self.blocks.len()));
                self.blocks.push(RuntimeBlock {
                    native,
                    params,
                    body,
                    start,
                    imports: names.clone(),
                    services: paths.clone(),
                    path,
                });
                tokens = &tokens[i + 1..];
            }
            if !tokens[0].text.is_empty() || public.len() != export.symbols.len() {
                return Err("expected one runtime block per public symbol".into());
            }
            return Ok(json!({"imports":paths,"runtime":public}));
        }
        if tokens
            .windows(2)
            .any(|p| p[0].text == "native" && p[1].text == ".")
        {
            return Err("pure modules cannot call native bindings".into());
        }
        if paths.iter().any(|p| p.starts_with("std.")) {
            return Err("pure modules cannot import runtime services".into());
        }
        let offset = tokens[0].start;
        let original = |mut d: crate::Diagnostic| {
            d.start += offset;
            d.end += offset;
            render(d)
        };
        let mut unit = syntax::parse(&source[offset..]).map_err(original)?;
        unit.require_builtin_types("local package")
            .and_then(|_| unit.reject_strings("local package"))
            .and_then(|_| unit.reject_floats("local package"))
            .map_err(original)?;
        let mut headers = syntax::Program::default();
        for (name, &symbol) in &names {
            let Symbol::Function(id) = symbol else {
                return Err("pure modules cannot import runtime blocks".into());
            };
            let mut f = self.program.functions[id].clone();
            f.name = name.clone();
            headers.functions.push(f);
        }
        crate::workspace_manifest::validate(
            &mut unit,
            std::iter::once(crate::workspace_manifest::signatures(&headers).as_str()),
        )
        .map_err(original)?;
        let mut public = BTreeMap::new();
        for (i, f) in unit.functions.iter().enumerate() {
            let id = self.program.functions.len() + i;
            if !f.returns.is_unsigned()
                || f.params.iter().any(|(_, t)| !t.is_unsigned())
                || !f.requires.is_empty()
                || !f.ensures.is_empty()
                || f.decreases.is_some()
            {
                return Err(format!(
                    "`{}`: runtime imports require unsigned functions without contracts or recursion",
                    f.name
                ));
            }
            names.insert(f.name.clone(), Symbol::Function(id));
            if export.symbols.contains(&f.name) {
                public.insert(&f.name,json!({"parameters":f.params.iter().map(|(_,ty)|ty.to_string()).collect::<Vec<_>>(),"returns":f.returns.to_string()}));
                self.exports
                    .insert(format!("{prefix}.{}", f.name), Symbol::Function(id));
            }
        }
        for symbol in &export.symbols {
            if !public.contains_key(symbol) {
                return Err(format!("missing public function `{symbol}`"));
            }
        }
        if public.len() != export.symbols.len() {
            return Err("duplicate public symbol".into());
        }
        let module = self.modules.len();
        self.modules.push(prefix.into());
        for pair in tokens.windows(2) {
            let text = pair[0].text;
            self.locations
                .push(Location::new(self.linked.len(), Some(module), &pair[0]));
            if let Some(Symbol::Function(id)) = names.get(text).filter(|_| pair[1].text == "(") {
                self.linked.push_str(&format!("pkgfn{id}"));
            } else {
                self.linked.push_str(text);
            }
            self.linked.push(' ');
        }
        let interface = json!({"imports":paths,"exports":public});
        self.program.functions.extend(unit.functions);
        Ok(interface)
    }

    fn compile(
        mut self,
        tokens: &[Token<'_>],
        imports: Imports,
        paths: Vec<String>,
    ) -> Result<Compilation, String> {
        let mut expanded = Expansion::default();
        expanded.expand(&self, tokens, &imports, &paths, &BTreeMap::new(), None)?;
        let mut source = String::from("program { ");
        for service in expanded.services {
            source += &format!("import {service}; ");
        }
        let offset = source.len();
        source += &expanded.body;
        let linked_error = |d: crate::Diagnostic| {
            Location::render(&self.locations, d, 0, |id| (&self.modules[id], 0))
        };
        if !self.linked.is_empty() {
            self.program.functions = syntax::parse(&self.linked).map_err(linked_error)?.functions;
        }
        engine::validate(&mut self.program).map_err(linked_error)?;
        let mut definitions=native::functions(&self.program,"#ifdef GILT_TASK_TRACE\n#error local packages do not support task tracing\n#endif\n#define checked package_checked\nstatic _Noreturn void trap(void) { fail(\"package arithmetic out of range\"); }\n".into())?;
        definitions.push_str("#undef checked\n");
        let mut calls = BTreeMap::new();
        for id in expanded.called {
            let f = &self.program.functions[id];
            let arity = f.params.len();
            calls.insert(format!("pkgcall{id}"), (id, arity));
            let args = (0..arity)
                .map(|i| format!("U a{i}"))
                .collect::<Vec<_>>()
                .join(",");
            let values = f
                .params
                .iter()
                .enumerate()
                .map(|(i, (_, ty))| format!("package_checked(a{i},0,{}ULL)", ty.maximum().unwrap()))
                .collect::<Vec<_>>()
                .join(",");
            definitions +=
                &format!("static U package_{id}({args}) {{ return f{id}({values}); }}\n");
        }
        if let Some(binding) = &self.binding {
            definitions += &binding.definitions();
        }
        let program = parse_linked(&source, false, Some(&calls), definitions).map_err(|d| {
            Location::render(&expanded.locations, d, offset, |id| {
                (self.blocks[id].path.as_str(), self.blocks[id].start)
            })
        })?;
        Ok(Compilation {
            binding: self
                .binding
                .filter(|_| program.services.transfers.contains_key("native")),
            required_services: program.required_services(),
            code: program.code,
            imports: program.services.imports,
            proof: None,
        })
    }
}

fn arguments(tokens: &[Token<'_>], i: &mut usize) -> Result<Vec<String>, String> {
    if tokens[*i].text != "(" {
        return Err("expected `(`".into());
    }
    *i += 1;
    let mut args = Vec::new();
    while tokens[*i].text != ")" {
        if !args.is_empty() {
            if tokens[*i].text != "," {
                return Err("expected `,`".into());
            }
            *i += 1;
        }
        let arg = tokens[*i].text;
        if !identifier(arg) || super::reserved_variable(arg) || args.iter().any(|a| a == arg) {
            return Err(format!("expected a distinct binding, found `{arg}`"));
        }
        args.push(arg.to_owned());
        *i += 1;
    }
    *i += 1;
    Ok(args)
}

struct Location {
    generated: usize,
    origin: Option<usize>,
    position: usize,
    text: String,
}

impl Location {
    fn new(generated: usize, origin: Option<usize>, token: &Token<'_>) -> Self {
        Self {
            generated,
            origin,
            position: token.start,
            text: token.text.into(),
        }
    }

    fn render<'a>(
        locations: &[Self],
        d: crate::Diagnostic,
        offset: usize,
        origin: impl FnOnce(usize) -> (&'a str, usize),
    ) -> String {
        let index = locations.partition_point(|loc| loc.generated + offset <= d.start);
        let Some(loc) = locations[..index].last() else {
            return d.message;
        };
        let (name, start) = loc.origin.map_or(("program", 0), origin);
        format!(
            "{name} at byte {} `{}`: {}",
            start + loc.position,
            loc.text,
            d.message
        )
    }
}

#[derive(Default)]
struct Expansion {
    body: String,
    services: BTreeSet<String>,
    called: BTreeSet<usize>,
    serial: usize,
    locations: Vec<Location>,
}

impl Expansion {
    fn expand(
        &mut self,
        graph: &Graph,
        tokens: &[Token<'_>],
        imports: &Imports,
        paths: &[String],
        bindings: &BTreeMap<String, String>,
        block_id: Option<usize>,
    ) -> Result<(), String> {
        let serial = self.serial;
        self.services
            .extend(paths.iter().filter(|s| s.starts_with("std.")).cloned());
        let resolve = |name: &str| {
            bindings.get(name).cloned().unwrap_or_else(|| {
                if serial == 0 {
                    name.into()
                } else {
                    format!("pkglocal{serial}_{name}")
                }
            })
        };
        let mut i = 0;
        while !tokens[i].text.is_empty() {
            if self.body.len() > 8 * 1024 * 1024 || self.serial > 4096 {
                return Err("runtime package expansion limit exceeded".into());
            }
            let text = tokens[i].text;
            self.locations
                .push(Location::new(self.body.len(), block_id, &tokens[i]));
            let field = i > 0 && tokens[i - 1].text == ".";
            let next = tokens[i + 1].text;
            if text.starts_with("pkgcall")
                || text.starts_with("pkglocal")
                || matches!(text, "pkgblock" | "pkgnative")
            {
                return Err(format!("reserved package identifier `{text}`"));
            }
            if !field
                && next == "("
                && let Some(symbol) = imports.get(text)
            {
                match *symbol {
                    Symbol::Function(id) => {
                        self.called.insert(id);
                        self.body += &format!("pkgcall{id} ");
                        i += 1;
                        continue;
                    }
                    Symbol::Block(id) => {
                        let block = &graph.blocks[id];
                        i += 1;
                        let args = arguments(tokens, &mut i)
                            .map_err(|e| format!("{}: {e}", block.path))?;
                        if tokens[i].text != ";" || args.len() != block.params.len() {
                            return Err(format!(
                                "{}: expected bindings {:?} followed by `;`",
                                block.path, block.params
                            ));
                        }
                        let locals = block
                            .params
                            .iter()
                            .cloned()
                            .zip(args.iter().map(|a| resolve(a)))
                            .collect();
                        let body = tokenize(&block.body, false, true).map_err(|d| d.message)?;
                        self.serial += 1;
                        self.body += "pkgblock ";
                        for arg in &args {
                            self.body += &resolve(arg);
                            self.body.push(' ');
                        }
                        self.body += "{ ";
                        self.expand(
                            graph,
                            &body,
                            &block.imports,
                            &block.services,
                            &locals,
                            Some(id),
                        )
                        .map_err(|e| format!("{}: {e}", block.path))?;
                        self.body += "} ";
                        i += 1;
                        continue;
                    }
                }
            }
            let service = next == "." && tokens.get(i + 3).is_some_and(|t| t.text == "(");
            if service && text == "native" {
                if !block_id.is_some_and(|id| graph.blocks[id].native) {
                    return Err("native calls require a trusted package binding".into());
                }
                self.body += "pkgnative ";
                i += 1;
                continue;
            }
            if service && !paths.iter().any(|p| p == &format!("std.v1.{text}")) {
                return Err(format!("declare `import std.v1.{text};` in this module"));
            }
            if serial != 0
                && identifier(text)
                && !field
                && !service
                && next != "("
                && !super::reserved_variable(text)
                && !matches!(text, "buffer" | "invariant" | "decreases")
            {
                self.body += &resolve(text);
            } else {
                self.body += text;
            }
            self.body.push(' ');
            i += 1;
        }
        Ok(())
    }
}

pub fn resolve(
    file: &Path,
    source: &str,
    unsupported: bool,
) -> Result<Option<(Compilation, Value)>, String> {
    if !source.contains("import") {
        return Ok(None);
    }
    let Ok(all) = tokenize(source, false, true) else {
        return Ok(None);
    };
    if !all
        .windows(2)
        .any(|p| p[0].text == "import" && p[1].text != "std" && identifier(p[1].text))
    {
        return Ok(None);
    }
    if unsupported || !cfg!(target_os = "linux") {
        return Err(
            "local package imports require the Linux native C runtime without verification".into(),
        );
    }
    let path = file.canonicalize().map_err(|e| e.to_string())?;
    let root = path
        .ancestors()
        .skip(1)
        .find(|p| p.join("gilt.json").is_file())
        .ok_or("local imports require gilt.json with declared dependencies")?;
    let mut graph = Graph::default();
    let (mut app, deps) = graph.visit(root, None)?;
    if all[0].text != "program" || all[1].text != "{" {
        return Err("local imports belong inside program".into());
    }
    let mut tokens = &all[2..];
    let (imports, paths) = graph
        .imports(&mut tokens, &deps)
        .map_err(|e| format!("{}: {e}", file.display()))?;
    app["imports"] = json!(paths);
    app["source_sha256"] = hash(source).into();
    let mut evidence = json!({"application":app,"packages":graph.packages});
    evidence["sha256"] = hash(evidence.to_string()).into();
    Ok(Some((graph.compile(tokens, imports, paths)?, evidence)))
}
