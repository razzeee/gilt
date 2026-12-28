use crate::manifest::Manifest;
use std::{collections::BTreeMap, fs};

pub(super) fn editable(uri: &str) -> Option<()> {
    let path = super::imports::file_path(uri)?;
    let parent = path.parent()?;
    let file = match fs::canonicalize(&path) {
        Ok(file) => {
            #[cfg(unix)]
            if std::os::unix::fs::MetadataExt::nlink(&file.metadata().ok()?) > 1 {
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
        if !manifest.try_exists().ok()? {
            continue;
        }
        let manifest = Manifest::parse(&super::snapshot::read(&manifest).ok()?).ok()?;
        let trusted = manifest.verify;
        let examples = trusted.examples.into_iter().flat_map(BTreeMap::into_values);
        for relative in std::iter::once(trusted.contracts).chain(examples) {
            let input = root.join(relative);
            if input == file || (input.try_exists().ok()? && input.canonicalize().ok()? == file) {
                return None;
            }
        }
    }
    Some(())
}
