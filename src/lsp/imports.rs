use super::{
    DOCUMENT_LIMIT, Encoding, Value,
    bindings::calls,
    documents::{Open, Project, file_path, project},
    json, syntax,
};
use crate::workspace_manifest::{self, Module};
use std::{
    cell::OnceCell,
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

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

fn workspace_root<'a>(path: &'a Path, open: &Open) -> Option<&'a Path> {
    match project(path, open, |_| {}).ok()? {
        Project::Modules(root) => Some(root),
        _ => None,
    }
}

fn read(path: &Path, open: &Open) -> Option<String> {
    if let Some(file) = open.get(path) {
        return Some(file.document.text.clone());
    }
    let meta = path.metadata().ok()?;
    if !meta.is_file() || meta.len() > DOCUMENT_LIMIT as u64 {
        return None;
    }
    fs::read_to_string(path).ok()
}

fn modules(root: &Path, open: &Open) -> Result<Option<Vec<Module>>, String> {
    let Some(manifest) = read(&root.join("modules.json"), open) else {
        return Ok(None);
    };
    match workspace_manifest::parse(manifest.as_bytes()) {
        Ok(modules) => Ok(Some(modules)),
        Err(_) => {
            if let Ok(entries) = serde_json::from_str::<Vec<Module>>(&manifest) {
                for entry in entries {
                    crate::validate_source_path(Path::new(&entry.file))?;
                }
            }
            Ok(None)
        }
    }
}

pub(super) struct Workspace<'a> {
    root: PathBuf,
    modules: Vec<Module>,
    paths: Vec<PathBuf>,
    sources: Vec<OnceCell<Option<Source>>>,
    open: &'a Open<'a>,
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

impl<'a> Workspace<'a> {
    pub(super) fn for_uri(
        uri: &str,
        open: &'a Open<'a>,
        #[cfg(feature = "editor")] recovery: &'a super::recovery::Index,
    ) -> Result<Option<Self>, String> {
        let Some(path) = file_path(uri) else {
            return Ok(None);
        };
        crate::validate_source_path(&path)?;
        let Some(root) = workspace_root(&path, open) else {
            return Ok(None);
        };
        let Some(modules) = modules(root, open)? else {
            return Ok(None);
        };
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
                return Ok(None);
            }
            paths.push(file);
        }
        Ok(Some(Self {
            root: root.into(),
            sources: (0..modules.len()).map(|_| OnceCell::new()).collect(),
            modules,
            paths,
            open,
            #[cfg(feature = "editor")]
            recovery,
        }))
    }

    fn source(&self, index: usize) -> Option<&Source> {
        self.sources[index]
            .get_or_init(|| self.load(index))
            .as_ref()
    }

    fn load(&self, index: usize) -> Option<Source> {
        let path = &self.paths[index];
        if workspace_root(path, self.open)? != self.root.as_path()
            || path
                .ancestors()
                .take_while(|p| *p != self.root.as_path())
                .any(Path::is_symlink)
        {
            return None;
        }
        let uri = match self.open.get(path) {
            Some(file) => file.uri.to_string(),
            None => file_uri(path)?,
        };
        let text = read(path, self.open)?;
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
        self.signatures(index).validate(&mut program).ok()?;
        calls(&program, &tokens, name)
    }

    fn signatures(&self, index: usize) -> Signatures {
        Signatures(
            self.modules[index]
                .imports
                .iter()
                .filter_map(|&dep| Some(workspace_manifest::signatures(&self.source(dep)?.program)))
                .collect(),
        )
    }

    fn preview(
        &self,
        provider: usize,
        name: &str,
        new: Option<&str>,
        encoding: Encoding,
    ) -> Option<Value> {
        let mut required = BTreeSet::from([provider]);
        for (id, module) in self.modules.iter().enumerate().rev() {
            if required.contains(&id) || module.imports.contains(&provider) {
                required.insert(id);
                required.extend(&module.imports);
            }
        }
        let mut original = vec![String::new(); self.modules.len()];
        let mut renamed = String::new();
        let mut changes = Vec::new();
        for id in required {
            let module = &self.modules[id];
            let source = self.source(id)?;
            let (program, header) = workspace_manifest::check_module(
                &source.text,
                module.imports.iter().map(|&i| original[i].as_str()),
            )
            .ok()?;
            original[id] = header;
            if id != provider && !module.imports.contains(&provider) {
                continue;
            }
            let mut sites = calls(&program, &source.tokens()?, name)?;
            if id == provider {
                sites.push(
                    program
                        .functions
                        .iter()
                        .find(|f| f.name == name)?
                        .name_start,
                );
            }
            let mut candidate = None;
            if !sites.is_empty() {
                super::rename::editable(&source.uri, self.open)?;
                let document = self.open.get(&self.paths[id])?.document;
                if let Some(new) = new {
                    sites.sort_unstable();
                    candidate = Some(super::rename::replace(&source.text, &sites, name, new)?);
                    changes.push(super::rename::change(
                        &source.uri,
                        document,
                        sites,
                        name.len(),
                        new,
                        encoding,
                    ));
                }
            }
            if new.is_none() {
                continue;
            }
            let (_, header) = workspace_manifest::check_module(
                candidate.as_deref().unwrap_or(&source.text),
                module.imports.iter().map(|&i| {
                    if i == provider {
                        renamed.as_str()
                    } else {
                        original[i].as_str()
                    }
                }),
            )
            .ok()?;
            if id == provider {
                renamed = header;
            }
        }
        Some(json!({"documentChanges":changes}))
    }
}

#[derive(Default)]
pub(super) struct Signatures(Vec<String>);

impl Signatures {
    pub fn validate(&self, program: &mut syntax::Program) -> Result<(), crate::Diagnostic> {
        if self.0.is_empty() && !program.records.is_empty() {
            return crate::engine::typecheck(program);
        }
        workspace_manifest::validate(program, self.0.iter().map(String::as_str))
    }
}

pub(super) fn signatures(uri: &str, workspace: Option<&Workspace>) -> Option<Signatures> {
    let path = file_path(uri)?;
    let workspace = workspace?;
    let index = workspace.paths.iter().position(|p| *p == path)?;
    Some(workspace.signatures(index))
}

pub(super) fn is_manifest(path: &Path) -> bool {
    matches!(
        path.file_name().and_then(|s| s.to_str()),
        Some("modules.json" | "gilt.json")
    )
}

pub(super) fn affected<'a>(path: &Path, open: &Open<'a>) -> Vec<&'a str> {
    let under = |root: &Path| {
        open.iter()
            .filter(|(p, _)| p.starts_with(root))
            .map(|(_, file)| file.uri)
            .collect()
    };
    if is_manifest(path)
        && let Some(root) = path.parent()
    {
        return under(root);
    }
    let Some(root) = workspace_root(path, open) else {
        return Vec::new();
    };
    let modules = match modules(root, open) {
        Ok(Some(modules)) => modules,
        Ok(None) => return Vec::new(),
        Err(_) => return under(root),
    };
    let Some(provider) = modules.iter().position(|m| root.join(&m.file) == path) else {
        return Vec::new();
    };
    modules
        .iter()
        .filter(|m| m.imports.contains(&provider))
        .filter_map(|m| Some(open.get(&root.join(&m.file))?.uri))
        .collect()
}

pub(super) fn standalone_rename(uri: &str, open: &Open) -> Option<()> {
    let path = file_path(uri)?;
    if let Project::Independent(root) = project(&path, open, |_| {}).ok()? {
        let modules = root.join("modules.json");
        if open.contains_key(&modules) || modules.try_exists().ok()? {
            return None;
        }
    }
    Some(())
}

pub(super) fn navigate(
    method: &str,
    params: &Value,
    encoding: Encoding,
    open: &Open,
    transactional: bool,
    workspace: Option<&Workspace>,
) -> Option<Value> {
    let rename = matches!(method, "textDocument/prepareRename" | "textDocument/rename");
    if !rename
        && !matches!(
            method,
            "textDocument/definition" | "textDocument/references" | "textDocument/hover"
        )
    {
        return None;
    }
    let path = file_path(params["textDocument"]["uri"].as_str()?)?;
    let Some(workspace) = workspace else {
        return (rename
            && matches!(
                project(&path, open, |_| {}),
                Ok(Project::Modules(_)) | Err(_)
            ))
        .then_some(Value::Null);
    };
    let index = workspace.paths.iter().position(|p| *p == path)?;
    let Some(source) = workspace.source(index) else {
        return rename.then_some(Value::Null);
    };
    let pos = encoding.offset(&source.text, &params["position"])?;
    let tokens = source.tokens()?;
    let token = tokens
        .iter()
        .find(|t| t.start <= pos && pos < t.start + t.text.len())?;
    let name = token.text;
    if super::bindings::resolve(&source.program, &tokens, *token)
        .is_some_and(|b| b.local_type.is_some())
    {
        return None;
    }
    let Some((provider, start)) = workspace.resolve(index, name) else {
        if rename {
            return Some(Value::Null);
        }
        return source
            .program
            .functions
            .iter()
            .any(|f| f.name == name)
            .then_some(Value::Null);
    };
    if !(index == provider && start == token.start)
        && !workspace
            .sites(index, name)
            .is_some_and(|sites| sites.contains(&token.start))
    {
        return rename.then_some(Value::Null);
    }
    let target = workspace.source(provider)?;
    if method == "textDocument/hover" {
        let f = target
            .program
            .functions
            .iter()
            .find(|f| f.name_start == start)?;
        let value = super::navigation::function_hover(&target.text, f);
        return Some(json!({"contents":{"kind":"plaintext","value":value}}));
    }
    let declaration = target.location(encoding, start, name);
    if rename {
        let new = if method == "textDocument/rename" {
            Some(params["newName"].as_str()?)
        } else {
            None
        };
        if !transactional {
            return Some(Value::Null);
        }
        return Some(match workspace.preview(provider, name, new, encoding) {
            None => Value::Null,
            Some(preview) if new.is_some() => preview,
            Some(_) => source.location(encoding, token.start, name)["range"].clone(),
        });
    }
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
