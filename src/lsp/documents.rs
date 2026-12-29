use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

pub(super) enum Project<'a> {
    Independent(&'a Path),
    Modules(&'a Path),
    Standalone,
}

pub(super) fn project<'a>(
    file: &'a Path,
    open: &Open,
    mut missing: impl FnMut(PathBuf),
) -> std::io::Result<Project<'a>> {
    let mut workspace = None;
    for root in file.ancestors().skip(1) {
        let manifest = root.join("gilt.json");
        if open.contains_key(&manifest) || manifest.try_exists()? {
            return Ok(Project::Independent(root));
        }
        missing(manifest);
        if workspace.is_none() {
            let modules = root.join("modules.json");
            if open.contains_key(&modules) || modules.try_exists()? {
                workspace = Some(root);
            } else {
                missing(modules);
            }
        }
        if root.join(".git").exists() {
            break;
        }
    }
    Ok(workspace.map_or(Project::Standalone, Project::Modules))
}

pub(super) struct Document {
    pub version: i64,
    pub text: String,
}

pub(super) type Documents = BTreeMap<String, Document>;

#[derive(Clone, Copy)]
pub(super) struct OpenFile<'a> {
    pub uri: &'a str,
    pub document: &'a Document,
}

#[derive(Default)]
pub(super) struct Open<'a>(BTreeMap<PathBuf, Vec<OpenFile<'a>>>);

impl<'a> Open<'a> {
    pub fn contains_key(&self, path: &Path) -> bool {
        self.0.contains_key(path)
    }

    pub fn has_duplicates(&self) -> bool {
        self.0.values().any(|files| files.len() > 1)
    }

    pub fn get(&self, path: &Path) -> Option<OpenFile<'a>> {
        match self.0.get(path)?.as_slice() {
            [file] => Some(*file),
            _ => None,
        }
    }

    pub fn uris<'b>(&'b self, path: &Path) -> impl Iterator<Item = &'a str> + use<'a, 'b> {
        self.0.get(path).into_iter().flatten().map(|file| file.uri)
    }

    pub fn under(&self, root: &Path) -> Vec<&'a str> {
        self.0
            .iter()
            .filter(|(path, _)| path.starts_with(root))
            .flat_map(|(_, files)| files.iter().map(|file| file.uri))
            .collect()
    }
}

pub(super) fn by_path(documents: &Documents) -> Open<'_> {
    let mut open = Open::default();
    for (uri, document) in documents {
        if let Some(path) = file_path(uri) {
            open.0
                .entry(path)
                .or_default()
                .push(OpenFile { uri, document });
        }
    }
    open
}

pub(super) fn file_path(uri: &str) -> Option<PathBuf> {
    let (scheme, rest) = uri.split_once(':')?;
    if !scheme.eq_ignore_ascii_case("file") || !rest.starts_with('/') || rest.contains(['?', '#']) {
        return None;
    }
    let path = if let Some(rest) = rest.strip_prefix("//") {
        let (authority, path) = rest.split_at(rest.find('/')?);
        if !authority.is_empty() && !decode(authority)?.eq_ignore_ascii_case("localhost") {
            return None;
        }
        path
    } else {
        rest
    };
    decode(path).map(PathBuf::from)
}

fn decode(path: &str) -> Option<String> {
    let mut bytes = path.bytes();
    let mut decoded = Vec::new();
    while let Some(byte) = bytes.next() {
        decoded.push(if byte == b'%' {
            let high = char::from(bytes.next()?).to_digit(16)?;
            let low = char::from(bytes.next()?).to_digit(16)?;
            (high * 16 + low) as u8
        } else {
            byte
        });
    }
    String::from_utf8(decoded).ok()
}
