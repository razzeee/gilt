use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, io, path::Path, process::Command};

pub(super) fn digest(path: &Path) -> io::Result<String> {
    let mut hash = Sha256::new();
    io::copy(&mut fs::File::open(path)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

pub fn native(dir: &Path) -> io::Result<Value> {
    let output = Command::new("gcc").arg("-dumpmachine").output()?;
    let abi = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() || abi.trim().is_empty() {
        return Err(io::Error::other("cannot determine GCC target ABI"));
    }
    artifact(dir, "program", "native", "c", abi.trim())
}

pub fn web(dir: &Path) -> io::Result<Value> {
    artifact(dir, "program.mjs", "web", "javascript", "es-module")
}

pub fn wasm(dir: &Path) -> io::Result<Value> {
    artifact(dir, "program.wasm", "wasm", "wasm", "wasm")
}

pub(super) fn artifact(
    dir: &Path,
    path: &str,
    target: &str,
    backend: &str,
    abi: &str,
) -> io::Result<Value> {
    Ok(json!({
        "path": path, "sha256": digest(&dir.join(path))?,
        "target": target, "backend": backend, "abi": abi,
        "execution": "not-run", "translation_validation": "not-run"
    }))
}

pub fn write(dir: &Path, report: &mut Value, artifacts: Vec<Value>) -> io::Result<()> {
    report["compiler"] = json!(concat!("gilt ", env!("CARGO_PKG_VERSION")));
    report["compiler_sha256"] = gilt::compiler_sha256()?.into();
    report["artifacts"] = Value::Array(artifacts);
    fs::write(dir.join("build.json"), serde_json::to_vec_pretty(report)?)
}
