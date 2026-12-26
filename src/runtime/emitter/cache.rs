use super::{Block, ELF, Emitter, calls};
use crate::{baseline::hash, profile};
use serde::{Deserialize, Serialize};
use std::{env, fs, io::Write, path::Path};

#[derive(Serialize, Deserialize)]
struct Fragment {
    image: Vec<u64>,
    branch: Vec<u64>,
    labels: Vec<(usize, usize)>,
}

impl Fragment {
    fn read(path: &Path, key: &str) -> Option<Self> {
        let data = fs::read(path).ok()?;
        let (digest, payload) = data.split_at_checked(64)?;
        if digest != hash([key.as_bytes(), payload].concat()).as_bytes() {
            return None;
        }
        serde_json::from_slice(payload).ok()
    }

    fn write(&self, path: &Path, key: &str) -> std::io::Result<()> {
        let dir = path.parent().unwrap();
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        let payload = serde_json::to_vec(self)?;
        let digest = hash([key.as_bytes(), &payload].concat());
        file.write_all(digest.as_bytes())?;
        file.write_all(&payload)?;
        file.persist(path)?;
        Ok(())
    }
}

impl Emitter {
    pub(super) fn emit_functions(&mut self, body: &Block) -> Result<bool, usize> {
        let Some(dir) = env::var_os("GILT_NATIVE_CACHE").filter(|p| Path::new(p).is_dir()) else {
            return Ok(false);
        };
        if self.args.len() < 3 || self.args[0] != 50 || self.vars["cursor"][0] != 4 {
            return Ok(false);
        }
        let mut starts = Vec::new();
        let (ops, extra) = self.args[3..].as_chunks::<2>();
        if !extra.is_empty() || ops.len() as u64 != self.args[2] {
            return Ok(false);
        }
        for (i, [opcode, _]) in ops.iter().enumerate() {
            if !(calls::DISPATCH..=calls::REQUIRE).contains(opcode) {
                return Ok(false);
            }
            if *opcode == calls::DISPATCH {
                starts.push(3 + 2 * i);
            }
        }
        if starts.first() != Some(&3) || starts.len() as u64 != self.args[1] {
            return Ok(false);
        }
        starts.push(self.args.len());
        let compiler = hash(concat!(
            env!("CARGO_PKG_VERSION"),
            ":linux-x86_64:direct:1:",
            include_str!("../emitter.rs"),
            include_str!("calls.rs"),
            include_str!("cache.rs")
        ));
        let emitter = hash(ELF);
        let mut reused = 0;
        for range in starts.windows(2) {
            let (start, end) = (range[0], range[1]);
            let key = hash(
                serde_json::to_vec(&(&compiler, &emitter, self.args[1], &self.args[start..end]))
                    .unwrap(),
            );
            let path = Path::new(&dir).join(&key);
            let pc = self.vars["pc"][0] as usize;
            if let Some(fragment) = Fragment::read(&path, &key)
                && pc + fragment.image.len() <= self.vars["image"].len()
            {
                let next = pc + fragment.image.len();
                self.vars.get_mut("image").unwrap()[pc..next].copy_from_slice(&fragment.image);
                self.vars.get_mut("branch").unwrap()[pc..next].copy_from_slice(&fragment.branch);
                for (id, offset) in fragment.labels {
                    self.vars.get_mut("label").unwrap()[id] = (pc + offset) as u64;
                }
                self.vars.get_mut("pc").unwrap()[0] = next as u64;
                self.vars.get_mut("cursor").unwrap()[0] = (end + 1) as u64;
                reused += 1;
                continue;
            }
            for _ in (start..end).step_by(2) {
                self.run(body)?;
            }
            let next = self.vars["pc"][0] as usize;
            if next <= self.vars["image"].len() {
                let fragment = Fragment {
                    image: self.vars["image"][pc..next].to_vec(),
                    branch: self.vars["branch"][pc..next].to_vec(),
                    labels: self.vars["label"]
                        .iter()
                        .enumerate()
                        .filter_map(|(id, &pos)| {
                            (pos as usize).checked_sub(pc).map(|offset| (id, offset))
                        })
                        .collect(),
                };
                let _ = fragment.write(&path, &key);
            }
        }
        profile::count("native.functions_reused", reused);
        profile::count("native.functions_compiled", starts.len() - 1 - reused);
        Ok(true)
    }
}
