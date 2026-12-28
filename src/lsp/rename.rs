use super::{
    Encoding,
    documents::{Document, Open},
};
use crate::manifest::Manifest;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs};

pub(super) fn replace(source: &str, sites: &[usize], name: &str, new: &str) -> Option<String> {
    if new.is_empty()
        || !new.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        || crate::syntax::Case::named(new).is_some()
        || new == "match"
    {
        return None;
    }
    candidate(source, sites, name.len(), new)
}

pub(super) fn candidate(source: &str, sites: &[usize], width: usize, new: &str) -> Option<String> {
    let size =
        (source.len() - sites.len() * width).checked_add(sites.len().checked_mul(new.len())?)?;
    if size > super::DOCUMENT_LIMIT {
        return None;
    }
    let mut candidate = String::with_capacity(size);
    let mut cursor = 0;
    for &start in sites {
        candidate.push_str(&source[cursor..start]);
        candidate.push_str(new);
        cursor = start + width;
    }
    candidate.push_str(&source[cursor..]);
    Some(candidate)
}

pub(super) fn change(
    uri: &str,
    document: &Document,
    sites: Vec<usize>,
    width: usize,
    new: &str,
    encoding: Encoding,
) -> Value {
    let mut range = super::ranges(&document.text, encoding, width);
    let edits = sites
        .into_iter()
        .map(|start| json!({"range":range(start),"newText":new}))
        .collect::<Vec<_>>();
    json!({"textDocument":{"uri":uri,"version":document.version},"edits":edits})
}

pub(super) fn editable(uri: &str, open: &Open) -> Option<()> {
    let path = super::documents::file_path(uri)?;
    let parent = path.parent()?;
    let file = match fs::canonicalize(&path) {
        Ok(file) => {
            let metadata = file.metadata().ok()?;
            if !metadata.is_file() || metadata.permissions().readonly() {
                return None;
            }
            #[cfg(unix)]
            if std::os::unix::fs::MetadataExt::nlink(&metadata) > 1 {
                return None;
            }
            file
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            parent.canonicalize().ok()?.join(path.file_name()?)
        }
        Err(_) => return None,
    };
    for root in file.parent()?.ancestors() {
        let manifest = root.join("gilt.json");
        let saved = manifest
            .try_exists()
            .ok()?
            .then(|| super::snapshot::read(&manifest))
            .transpose()
            .ok()?;
        let current = open.get(&manifest).map(|file| file.document.text.as_str());
        for text in saved.as_deref().into_iter().chain(current) {
            let trusted = Manifest::parse(text).ok()?.verify;
            let examples = trusted.examples.into_iter().flat_map(BTreeMap::into_values);
            for relative in std::iter::once(trusted.contracts).chain(examples) {
                let input = root.join(relative);
                if input == file || (input.try_exists().ok()? && input.canonicalize().ok()? == file)
                {
                    return None;
                }
            }
        }
    }
    Some(())
}
