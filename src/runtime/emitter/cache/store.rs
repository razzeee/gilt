use crate::profile;
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

pub(super) struct Store {
    dir: PathBuf,
    _lock: fs::File,
    budget: u64,
}

impl Store {
    pub fn open(dir: PathBuf) -> io::Result<Self> {
        let lock = fs::File::open(&dir)?;
        lock.try_lock()?;
        let budget = match env::var_os("GILT_NATIVE_CACHE_BYTES") {
            None => 64 * 1024 * 1024,
            Some(value) => value.to_string_lossy().parse().unwrap_or(0),
        };
        let store = Self {
            dir,
            _lock: lock,
            budget,
        };
        store.prune()?;
        Ok(store)
    }

    fn prune(&self) -> io::Result<u64> {
        let mut files = Vec::new();
        let mut bytes = 0;
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                continue;
            }
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(".gilt-part-") {
                fs::remove_file(entry.path())?;
            } else if name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit()) {
                let metadata = entry.metadata()?;
                bytes += metadata.len();
                files.push((metadata.modified()?, entry.path(), metadata.len()));
            }
        }
        if bytes > self.budget {
            files.sort_unstable();
            for (_, path, size) in files {
                fs::remove_file(path)?;
                bytes -= size;
                if bytes <= self.budget {
                    break;
                }
            }
        }
        Ok(bytes)
    }

    pub fn path(&self, key: &str) -> PathBuf {
        self.dir.join(key)
    }

    pub fn publish(&self, path: &Path, digest: &str, payload: &[u8]) -> io::Result<()> {
        if (digest.len() + payload.len()) as u64 > self.budget {
            return Ok(());
        }
        let mut file = tempfile::Builder::new()
            .prefix(".gilt-part-")
            .tempfile_in(&self.dir)?;
        file.write_all(digest.as_bytes())?;
        file.write_all(payload)?;
        file.persist(path)?;
        Ok(())
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        if let Ok(bytes) = self.prune() {
            profile::count("native.cache_retained_bytes", bytes as usize);
        }
    }
}
