use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::Command};

const GILT: &str = env!("CARGO_BIN_EXE_gilt");

fn digest(path: impl AsRef<Path>) -> String {
    format!("{:x}", Sha256::digest(fs::read(path).unwrap()))
}

fn build(args: &[&str], out: &Path) -> Value {
    let result = Command::new(GILT)
        .args(args)
        .arg("--out")
        .arg(out)
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    let report: Value = serde_json::from_slice(&result.stdout).unwrap();
    let saved: Value = serde_json::from_slice(&fs::read(out.join("build.json")).unwrap()).unwrap();
    assert_eq!(report, saved);
    report
}

#[test]
#[ignore = "requires Z3"]
fn proved_wasm_has_no_execution_or_translation_validation() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("out");
    let source = "examples/transfer.proof";
    let baseline = "examples/transfer.contracts.json";
    let report = build(
        &["build", source, "--baseline", baseline, "--target", "wasm"],
        &out,
    );
    assert_eq!(report["source_sha256"], digest(source));
    assert_eq!(report["baseline_sha256"], digest(baseline));
    assert_eq!(report["source_proof"]["status"], "passed");
    assert_eq!(report["compiler_sha256"], digest(GILT));
    assert_eq!(
        report["compiler"],
        format!("gilt {}", include_str!("../VERSION").trim_end())
    );
    assert_eq!(report["artifacts"].as_array().unwrap().len(), 1);
    let wasm = &report["artifacts"][0];
    assert_eq!(wasm["target"], "wasm");
    assert_eq!(wasm["backend"], "wasm");
    assert_eq!(wasm["abi"], "wasm");
    assert_eq!(wasm["path"], "program.wasm");
    assert_eq!(wasm["sha256"], digest(out.join("program.wasm")));
    assert_eq!(wasm["execution"], "not-run");
    assert_eq!(wasm["translation_validation"], "not-run");
    assert_eq!(report["executables_validated"], false);
}
