use super::{Block, ELF, Emitter, branches, calls};
use crate::cache_store::Store;
use crate::{baseline::hash, profile};
use serde::{Deserialize, Serialize};
use std::{env, fs, path::Path};

mod dependencies;

const OPTIONS: &str = "native:direct:exe:checked:2";

fn cache_key(
    compiler: &str,
    abi: &str,
    options: &str,
    emitter: &str,
    count: u64,
    words: &[u64],
    dependency: &str,
) -> String {
    let identity = (compiler, abi, options);
    hash(serde_json::to_vec(&(identity, emitter, count, words, dependency)).unwrap())
}

#[derive(Serialize, Deserialize)]
struct Fragment {
    image: Vec<u64>,
    branch: Vec<u64>,
    labels: Vec<(usize, usize)>,
}

impl Fragment {
    fn capture(machine: &Emitter<'_>, pc: usize, start: usize, first_label: usize) -> Option<Self> {
        let next = machine.vars["pc"][0] as usize;
        let local = |id: usize| if id >= first_label { id - start } else { id };
        Some(Self {
            image: machine.vars["image"].get(pc..next)?.to_vec(),
            branch: machine.vars["branch"]
                .get(pc..next)?
                .iter()
                .map(|&id| local(id as usize) as u64)
                .collect(),
            labels: machine.vars["label"]
                .iter()
                .enumerate()
                .filter_map(|(id, &pos)| {
                    (pos as usize)
                        .checked_sub(pc)
                        .map(|offset| (local(id), offset))
                })
                .collect(),
        })
    }

    fn read(path: &Path, key: &str) -> Option<Self> {
        let metadata = path.symlink_metadata().ok()?;
        if !metadata.is_file() || metadata.len() > 2 * 1024 * 1024 {
            return None;
        }
        let data = fs::read(path).ok()?;
        let (digest, payload) = data.split_at_checked(64)?;
        if digest != hash([key.as_bytes(), payload].concat()).as_bytes() {
            return None;
        }
        serde_json::from_slice(payload).ok()
    }

    fn write(&self, store: &Store, path: &Path, key: &str) -> std::io::Result<()> {
        let payload = serde_json::to_vec(self)?;
        let digest = hash([key.as_bytes(), &payload].concat());
        store.publish(path, &digest, &payload)
    }
}

impl Emitter<'_> {
    pub(super) fn emit_functions(&mut self, body: &Block) -> Result<bool, super::EmitError> {
        let Some(dir) = env::var_os("GILT_NATIVE_CACHE").filter(|p| Path::new(p).is_dir()) else {
            return Ok(false);
        };
        if self.args.len() < 3
            || self.args[0] != 50
            || self.vars["cursor"][0] != 4
            || self.vars["writing"][0] != 0
        {
            return Ok(false);
        }
        let Some(program) = self.program else {
            return Ok(false);
        };
        let mut starts = Vec::new();
        let (ops, extra) = self.args[3..].as_chunks::<2>();
        if !extra.is_empty() || ops.len() as u64 != self.args[2] {
            return Ok(false);
        }
        for (i, [opcode, _]) in ops.iter().enumerate() {
            if *opcode == calls::DISPATCH {
                starts.push(3 + 2 * i);
            }
        }
        if starts.first() != Some(&3) || starts.len() as u64 != self.args[1] {
            return Ok(false);
        }
        starts.push(self.args.len());
        let Ok(store) = Store::open(
            dir.into(),
            "native-v1",
            "GILT_NATIVE_CACHE_BYTES",
            "native.cache_retained_bytes",
        ) else {
            return Ok(false);
        };
        let Ok(digest) = crate::compiler_sha256() else {
            return Ok(false);
        };
        let emitter = hash(ELF);
        let first_label = self.vars["first_label"][0] as usize;
        let mut reused = 0;
        let dependencies = dependencies::keys(program);
        'functions: for (function, range) in program.functions.iter().zip(starts.windows(2)) {
            let (start, end) = (range[0], range[1]);
            let mut words = self.args[start..end].to_vec();
            for [op, operand] in words.as_chunks_mut::<2>().0 {
                if branches::local_label(*op) {
                    *operand -= start as u64;
                }
            }
            let key = cache_key(
                digest,
                super::DIRECT_ABI,
                OPTIONS,
                &emitter,
                self.args[1],
                &words,
                &dependencies[function.name.as_str()],
            );
            let path = store.path(&key);
            let pc = self.vars["pc"][0] as usize;
            let relocate = |id: usize| {
                if id >= first_label {
                    id.saturating_add(start)
                } else {
                    id
                }
            };
            let valid = |id| relocate(id) < first_label + self.args.len();
            if let Some(fragment) = Fragment::read(&path, &key)
                && !fragment.image.is_empty()
                && pc + fragment.image.len() < self.vars["chunk_limit"][0] as usize
                && fragment.image.iter().all(|&b| b <= 255)
                && fragment.branch.len() == fragment.image.len()
                && fragment.branch.iter().enumerate().all(|(i, &id)| {
                    id == 0 || (i + 4 <= fragment.image.len() && valid(id as usize))
                })
                && fragment.labels.len() >= 2
                && fragment
                    .labels
                    .iter()
                    .all(|&(id, offset)| valid(id) && offset < fragment.image.len())
            {
                let next = pc + fragment.image.len();
                self.vars.get_mut("image").unwrap()[pc..next].copy_from_slice(&fragment.image);
                for (target, id) in self.vars.get_mut("branch").unwrap()[pc..next]
                    .iter_mut()
                    .zip(fragment.branch)
                {
                    *target = relocate(id as usize) as u64;
                }
                for (id, offset) in fragment.labels {
                    let labels = self.vars.get_mut("label").unwrap();
                    let id = relocate(id);
                    Self::grow(labels, id)?;
                    labels[id] = (pc + offset) as u64;
                }
                self.vars.get_mut("pc").unwrap()[0] = next as u64;
                self.vars.get_mut("cursor").unwrap()[0] = (end + 1) as u64;
                reused += 1;
                continue;
            }
            for _ in (start..end).step_by(2) {
                self.run(body)?;
                if self.vars["limit"] != self.vars["end_words"] {
                    break 'functions;
                }
            }
            if let Some(fragment) = Fragment::capture(self, pc, start, first_label) {
                let _ = fragment.write(&store, &path, &key);
            }
        }
        profile::count("native.functions_reused", reused);
        profile::count("native.functions_compiled", starts.len() - 1 - reused);
        Ok(true)
    }
}

#[test]
fn cache_identity_separates_compiler_abi_and_options() {
    let key = |compiler, abi, options| {
        cache_key(
            compiler,
            abi,
            options,
            "elf",
            1,
            &[calls::DISPATCH, 0],
            "dependency",
        )
    };
    let current = key("compiler", super::DIRECT_ABI, OPTIONS);
    assert_ne!(current, key("other", super::DIRECT_ABI, OPTIONS));
    assert_ne!(current, key("compiler", "aarch64-linux", OPTIONS));
    assert_ne!(
        current,
        key("compiler", super::DIRECT_ABI, "native:direct:exe:checked:1")
    );
}
