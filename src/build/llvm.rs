use gilt::{profile, syntax::Program};
use std::{fs, path::Path, process::Command};

pub(super) fn build(
    program: &Program,
    dir: &Path,
) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let ir = gilt::llvm::emit(program)?;
    profile::count("native.llvm_bytes", ir.len());
    fs::write(dir.join("program.ll"), ir)?;
    let output = Command::new("clang")
        .arg("-O2")
        .arg(dir.join("program.ll"))
        .arg("-o")
        .arg(dir.join("program"))
        .output()
        .map_err(|e| format!("native llvm: cannot run clang: {e}"))?;
    fs::write(dir.join("compiler.log"), &output.stderr)?;
    if !output.status.success() {
        return Err(format!(
            "native llvm: clang failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    let target = Command::new("clang").arg("-dumpmachine").output()?;
    let abi = String::from_utf8(target.stdout)?;
    if !target.status.success() || abi.trim().is_empty() {
        return Err("cannot determine Clang target ABI".into());
    }
    profile::count(
        "native.binary_bytes",
        fs::metadata(dir.join("program"))?.len() as usize,
    );
    Ok(super::evidence::artifact(
        dir,
        "program",
        "native",
        "llvm",
        abi.trim(),
    )?)
}
