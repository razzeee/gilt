use crate::manifest::Manifest;
use serde_json::Value;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Component, Path, PathBuf},
};

fn file_path(uri: &str) -> Option<PathBuf> {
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

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn relative(path: &Path) -> bool {
    !path.is_absolute() && !path.components().any(|c| c == Component::ParentDir)
}

fn read(path: &Path) -> Result<String> {
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.len() > super::DOCUMENT_LIMIT as u64 || path.canonicalize()? != path
    {
        return Err(format!("expected a regular project input: {}", path.display()).into());
    }
    Ok(fs::read_to_string(path)?)
}

#[derive(Default)]
pub(super) struct Snapshot {
    pub baseline: Option<String>,
    inputs: BTreeMap<PathBuf, Option<String>>,
    open_dependencies: BTreeSet<PathBuf>,
}

impl Snapshot {
    pub fn monitor<T>(&self, cancel: &AtomicBool, prove: impl FnOnce() -> T) -> (T, bool) {
        std::thread::scope(|scope| {
            let (done, receiver) = mpsc::channel::<()>();
            let watcher = scope.spawn(move || {
                while receiver.recv_timeout(std::time::Duration::from_millis(100))
                    == Err(mpsc::RecvTimeoutError::Timeout)
                {
                    if self.changed() {
                        cancel.store(true, Ordering::Relaxed);
                        return true;
                    }
                }
                false
            });
            let result = prove();
            drop(done);
            (result, watcher.join().unwrap())
        })
    }

    pub fn changed(&self) -> bool {
        self.inputs.iter().any(|(path, text)| match text {
            Some(text) => read(path).as_ref().ok() != Some(text),
            None => path.try_exists().unwrap_or(true),
        })
    }

    pub fn includes(&self, uri: &str) -> bool {
        file_path(uri)
            .is_some_and(|p| self.inputs.contains_key(&p) || self.open_dependencies.contains(&p))
    }

    pub fn within(uri: &str, folder: &str) -> bool {
        file_path(uri)
            .zip(file_path(folder))
            .is_some_and(|(file, root)| file.starts_with(root))
    }

    fn dependency(&mut self, path: PathBuf, open: &BTreeMap<PathBuf, &String>) -> Result<String> {
        if let Some(text) = open.get(&path) {
            self.open_dependencies.insert(path);
            return Ok((*text).clone());
        }
        let text = read(&path)?;
        self.inputs.insert(path, Some(text.clone()));
        Ok(text)
    }

    fn modules(
        &mut self,
        file: &Path,
        root: &Path,
        open: &BTreeMap<PathBuf, &String>,
    ) -> Result<()> {
        let manifest = self.dependency(root.join("modules.json"), open)?;
        let modules = crate::workspace_manifest::parse(manifest.as_bytes())?;
        let mut paths = BTreeSet::new();
        for module in &modules {
            let path = Path::new(&module.file);
            if !relative(path) || !paths.insert(path) {
                return Err("invalid or duplicate module path".into());
            }
        }
        if let Some(module) = modules.iter().find(|m| root.join(&m.file) == file) {
            for &index in &module.imports {
                self.dependency(root.join(&modules[index].file), open)?;
            }
        }
        Ok(())
    }

    pub fn capture(uri: &str, documents: &BTreeMap<String, (i64, String)>) -> Result<Self> {
        let Some(file) = file_path(uri) else {
            return Ok(Self::default());
        };
        let mut snapshot = Self::default();
        let open: BTreeMap<_, _> = documents
            .iter()
            .filter_map(|(uri, (_, text))| Some((file_path(uri)?, text)))
            .collect();
        let trusted = |path: &Path, snapshot: &mut Self| -> Result<String> {
            let text = read(path)?;
            if open.get(path).is_some_and(|s| **s != text) {
                return Err(format!("unsaved project input: {}", path.display()).into());
            }
            snapshot.inputs.insert(path.into(), Some(text.clone()));
            Ok(text)
        };
        let mut workspace = None;
        for root in file.ancestors().skip(1) {
            let manifest = root.join("gilt.json");
            if manifest.try_exists()? || open.contains_key(&manifest) {
                let m = Manifest::parse(&trusted(&manifest, &mut snapshot)?)?;
                let name = file.strip_prefix(root)?;
                if !relative(name)
                    || !m.sources.iter().all(|p| relative(p))
                    || !m.sources.iter().any(|p| file.starts_with(root.join(p)))
                {
                    return Err("document outside project sources".into());
                }
                let mut input = |path: &Path| -> Result<String> {
                    if !relative(path) || root.join(path) == file {
                        return Err("expected a separate project-relative trusted input".into());
                    }
                    trusted(&root.join(path), &mut snapshot)
                };
                let contracts: BTreeMap<PathBuf, Value> =
                    serde_json::from_str(&input(&m.verify.contracts)?)?;
                let baseline = contracts
                    .get(name)
                    .ok_or("missing project contract")?
                    .to_string();
                if let Some(paths) = m.verify.examples {
                    input(
                        paths
                            .get(name.to_str().ok_or("expected UTF-8 path")?)
                            .ok_or("missing trusted examples")?,
                    )?;
                }
                snapshot.baseline = Some(baseline);
                return Ok(snapshot);
            }
            snapshot.inputs.insert(manifest, None);
            if workspace.is_none() {
                let modules = root.join("modules.json");
                if modules.try_exists()? || open.contains_key(&modules) {
                    workspace = Some(root);
                } else {
                    snapshot.inputs.insert(modules, None);
                }
            }
            if root.join(".git").exists() {
                break;
            }
        }
        if let Some(root) = workspace {
            snapshot.modules(&file, root, &open)?;
        }
        Ok(snapshot)
    }
}
