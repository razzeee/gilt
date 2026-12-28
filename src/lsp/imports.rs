use super::{BTreeMap, DOCUMENT_LIMIT, Encoding, Value, bindings::calls, json, syntax};
use crate::workspace_manifest::{self, Module};
use std::{
    cell::OnceCell,
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

pub(super) fn file_path(uri: &str) -> Option<PathBuf> {
    let path = uri.strip_prefix("file://")?;
    if !path.starts_with('/') {
        return None;
    }
    let mut bytes = path.bytes();
    let mut decoded = Vec::new();
    while let Some(b) = bytes.next() {
        decoded.push(if b == b'%' {
            let pair = [bytes.next()?, bytes.next()?];
            u8::from_str_radix(std::str::from_utf8(&pair).ok()?, 16).ok()?
        } else {
            b
        });
    }
    Some(PathBuf::from(String::from_utf8(decoded).ok()?))
}

fn file_uri(path: &Path) -> Option<String> {
    use std::fmt::Write;
    let mut uri = String::from("file://");
    for b in path.to_str()?.bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
            uri.push(b as char);
        } else {
            write!(uri, "%{b:02X}").ok()?;
        }
    }
    Some(uri)
}

type Open<'a> = BTreeMap<PathBuf, (&'a str, &'a str)>;

fn workspace_root<'a>(path: &'a Path, open: &Open) -> Option<&'a Path> {
    path.parent()?.ancestors().find(|dir| {
        let manifest = dir.join("modules.json");
        open.contains_key(&manifest)
            || manifest.is_file()
            || dir.join(".git").exists()
            || dir.join("gilt.json").exists()
    })
}

fn read(path: &Path, open: &Open) -> Option<String> {
    if let Some((_, text)) = open.get(path) {
        return Some(text.to_string());
    }
    let meta = path.metadata().ok()?;
    if !meta.is_file() || meta.len() > DOCUMENT_LIMIT as u64 {
        return None;
    }
    fs::read_to_string(path).ok()
}

struct Workspace<'a> {
    root: &'a Path,
    modules: Vec<Module>,
    paths: Vec<PathBuf>,
    sources: Vec<OnceCell<Option<Source>>>,
    open: Open<'a>,
    #[cfg(feature = "editor")]
    recovery: &'a super::recovery::Index,
}

struct Source {
    uri: String,
    text: String,
    recovered: Option<String>,
    program: syntax::Program,
}

impl Source {
    fn tokens(&self) -> Option<Vec<syntax::Token<'_>>> {
        syntax::tokenize(
            self.recovered.as_deref().unwrap_or(&self.text),
            false,
            false,
        )
        .ok()
    }

    fn location(&self, encoding: Encoding, start: usize, name: &str) -> Value {
        json!({"uri":self.uri,"range":{"start":encoding.position(&self.text,start),"end":encoding.position(&self.text,start+name.len())}})
    }
}

impl Workspace<'_> {
    fn source(&self, index: usize) -> Option<&Source> {
        self.sources[index]
            .get_or_init(|| self.load(index))
            .as_ref()
    }

    fn load(&self, index: usize) -> Option<Source> {
        let path = &self.paths[index];
        if workspace_root(path, &self.open)? != self.root
            || path
                .ancestors()
                .take_while(|p| *p != self.root)
                .any(Path::is_symlink)
        {
            return None;
        }
        let uri = match self.open.get(path) {
            Some((uri, _)) => uri.to_string(),
            None => file_uri(path)?,
        };
        let text = read(path, &self.open)?;
        let (program, recovered) = match syntax::parse(&text) {
            Ok(program) => (program, None),
            #[cfg(feature = "editor")]
            Err(_) => {
                let input = self.recovery.recover(&uri, &text)?;
                (syntax::parse(&input).ok()?, Some(input))
            }
            #[cfg(not(feature = "editor"))]
            Err(_) => return None,
        };
        Some(Source {
            uri,
            text,
            program,
            recovered,
        })
    }

    fn resolve(&self, index: usize, name: &str) -> Option<(usize, usize)> {
        let mut found = None;
        for &id in std::iter::once(&index).chain(&self.modules[index].imports) {
            for f in &self.source(id)?.program.functions {
                if f.name == name && found.replace((id, f.name_start)).is_some() {
                    return None;
                }
            }
        }
        found
    }

    fn sites(&self, index: usize, name: &str) -> Option<Vec<usize>> {
        let source = self.source(index)?;
        let tokens = source.tokens()?;
        if syntax::Case::named(name).is_none() {
            return calls(&source.program, &tokens, name);
        }
        let mut program = source.program.clone();
        let local = program.functions.len();
        for &dep in &self.modules[index].imports {
            program
                .functions
                .extend_from_slice(&self.source(dep)?.program.functions);
        }
        crate::engine::validate(&mut program).ok()?;
        program.functions.truncate(local);
        calls(&program, &tokens, name)
    }
}

pub(super) fn navigate(
    method: &str,
    params: &Value,
    encoding: Encoding,
    documents: &BTreeMap<String, (i64, String)>,
    #[cfg(feature = "editor")] recovery: &super::recovery::Index,
) -> Option<Value> {
    if !matches!(
        method,
        "textDocument/definition" | "textDocument/references"
    ) {
        return None;
    }
    let path = file_path(params["textDocument"]["uri"].as_str()?)?;
    let open: Open = documents
        .iter()
        .filter_map(|(uri, (_, text))| Some((file_path(uri)?, (uri.as_str(), text.as_str()))))
        .collect();
    let root = workspace_root(&path, &open)?;
    let manifest = read(&root.join("modules.json"), &open)?;
    let modules = workspace_manifest::parse(manifest.as_bytes()).ok()?;
    let mut paths = Vec::new();
    let mut unique = BTreeSet::new();
    for module in &modules {
        let file = root.join(&module.file);
        if !file.starts_with(root)
            || file
                .components()
                .any(|c| c == std::path::Component::ParentDir)
            || !unique.insert(file.clone())
        {
            return None;
        }
        paths.push(file);
    }
    let index = paths.iter().position(|p| *p == path)?;
    let workspace = Workspace {
        root,
        sources: (0..modules.len()).map(|_| OnceCell::new()).collect(),
        modules,
        paths,
        open,
        #[cfg(feature = "editor")]
        recovery,
    };
    let source = workspace.source(index)?;
    let pos = encoding.offset(&source.text, &params["position"])?;
    let tokens = source.tokens()?;
    let token = tokens
        .iter()
        .find(|t| t.start <= pos && pos < t.start + t.text.len())?;
    let name = token.text;
    let Some((provider, start)) = workspace.resolve(index, name) else {
        return source
            .program
            .functions
            .iter()
            .any(|f| f.name == name)
            .then_some(Value::Null);
    };
    if !(index == provider && start == token.start)
        && !workspace.sites(index, name)?.contains(&token.start)
    {
        return None;
    }
    let declaration = workspace.source(provider)?.location(encoding, start, name);
    if method == "textDocument/definition" {
        return Some(declaration);
    }
    let mut locations = Vec::new();
    if params["context"]["includeDeclaration"] == true {
        locations.push(declaration);
    }
    for (id, module) in workspace.modules.iter().enumerate() {
        if (id == provider || module.imports.contains(&provider))
            && workspace.resolve(id, name) == Some((provider, start))
            && let Some(mut sites) = workspace.sites(id, name)
        {
            let source = workspace.source(id)?;
            sites.sort_unstable();
            let mut range = super::ranges(&source.text, encoding, name.len());
            locations.extend(
                sites
                    .into_iter()
                    .map(|pos| json!({"uri":source.uri,"range":range(pos)})),
            );
        }
    }
    Some(Value::Array(locations))
}
