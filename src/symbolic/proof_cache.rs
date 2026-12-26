use crate::{baseline::hash, cache_store::Store};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

pub(super) struct ProofCache {
    store: Store,
    identity: String,
}

impl ProofCache {
    pub(super) fn open(solver: &str, version: &str, options: &str, trusted: &str) -> Option<Self> {
        let root = PathBuf::from(env::var_os("GILT_PROOF_CACHE")?);
        let dir = root.join("proof-v1");
        if !Store::private(&root) || (dir.try_exists().ok()? && !Store::private(&dir)) {
            return None;
        }
        let store = Store::open(
            root,
            "proof-v1",
            "GILT_PROOF_CACHE_BYTES",
            "proof.cache_retained_bytes",
        )
        .ok()?;
        if !Store::private(&dir) {
            return None;
        }
        let path = if Path::new(solver).components().count() > 1 {
            PathBuf::from(solver)
        } else {
            env::split_paths(&env::var_os("PATH")?)
                .map(|dir| dir.join(solver))
                .find(|p| {
                    #[cfg(any(target_os = "linux", target_vendor = "apple"))]
                    {
                        p.is_file() && rustix::fs::access(p, rustix::fs::Access::EXEC_OK).is_ok()
                    }
                    #[cfg(not(any(target_os = "linux", target_vendor = "apple")))]
                    {
                        p.is_file()
                    }
                })?
        };
        let identity = hash(
            serde_json::to_vec(&(
                crate::compiler_sha256().ok()?,
                path.canonicalize().ok()?,
                hash(fs::read(path).ok()?),
                version,
                ["-in", "-smt2"],
                options,
                hash(trusted),
            ))
            .ok()?,
        );
        Some(Self { store, identity })
    }

    pub(super) fn verified(
        &self,
        reach: &str,
        failure: &str,
        shared: usize,
        solve: impl FnOnce() -> Result<(String, String), String>,
    ) -> Result<((String, String), bool), String> {
        let key = hash(serde_json::to_vec(&(&self.identity, reach, failure, shared)).unwrap());
        let path = self.store.path(&key);
        let digest = hash(format!("sat unsat {key}"));
        if path
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() == 64)
            && fs::read(&path).is_ok_and(|data| data == digest.as_bytes())
        {
            return Ok((("sat".into(), "unsat".into()), true));
        }
        let answers = solve()?;
        if answers.0 == "sat" && answers.1 == "unsat" {
            let _ = self.store.publish(&path, &digest, &[]);
        }
        Ok((answers, false))
    }
}
