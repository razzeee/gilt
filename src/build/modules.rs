use super::evidence;
use gilt::{baseline, syntax::Program, web};
use serde_json::json;
use std::{fs, path::Path};

pub(crate) fn build(
    source: &str,
    program: &Program,
    out: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    if out.is_symlink() || out.try_exists()? {
        return Err("runtime output must be a new directory".into());
    }
    program
        .require_non_generic_functions("web module")
        .map_err(|d| d.message)?;
    if program.functions.is_empty() {
        return Err("runtime module requires at least one function".into());
    }
    for f in &program.functions {
        if !f.requires.is_empty() || !f.ensures.is_empty() || f.decreases.is_some() {
            return Err(format!(
                "runtime module does not support contracts or recursion in `{}`",
                f.name
            )
            .into());
        }
    }
    let wasm = crate::wasm::emit_runtime(program)?;
    let javascript = web::emit_runtime(program).map_err(|e| e.message)?;
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let temp = tempfile::tempdir_in(parent)?;
    let dir = temp.path();
    fs::write(dir.join("program.wasm"), wasm)?;
    fs::write(dir.join("program.mjs"), javascript)?;
    let artifacts = vec![
        evidence::artifact(dir, "program.mjs", "web", "javascript", "gilt-js-v2")?,
        evidence::artifact(dir, "program.wasm", "wasm", "wasm", "gilt-wasm-v1")?,
    ];
    let mut report = json!({"target":"web,wasm","targets":["web","wasm"],"source_sha256":baseline::hash(source),"baseline_sha256":null,"source_proof":null,"evidence_kind":"runtime-checks-only","executables_validated":false});
    evidence::write(dir, &mut report, artifacts)?;
    super::publish(dir, out)?;
    println!("{report}");
    Ok(())
}
