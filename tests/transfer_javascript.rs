use serde_json::Value;
use std::{fs, path::Path, process::Command};

fn check(module: &Path, options: &[&str], success: bool) -> Value {
    let output = Command::new("python3")
        .arg("scripts/check_transfer_javascript.py")
        .arg(module)
        .args(options)
        .output()
        .unwrap();
    assert_eq!(output.status.success(), success, "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
#[ignore = "requires Node and Python"]
fn javascript_transfer_evidence_matches_the_runtime_module() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("modules");
    let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .args([
            "runtime",
            "examples/transfer_result.gilt",
            "--emit",
            "module",
            "--out",
        ])
        .arg(&dir)
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    let report: Value = serde_json::from_slice(&build.stdout).unwrap();
    let module = dir.join("program.mjs");
    let evidence = check(&module, &[], true);
    assert_eq!(evidence["execution"], "passed");
    assert_eq!(evidence["target"], "web");
    assert_eq!(evidence["backend"], "javascript");
    assert_eq!(evidence["abi"], report["artifacts"][0]["abi"]);
    assert_eq!(evidence["entry_point"], "transfer");
    assert_eq!(
        evidence["artifact_sha256"],
        report["artifacts"][0]["sha256"]
    );
    assert_eq!(evidence["cases_checked"], 8);
    assert_eq!(evidence["compiler"], "production");
    assert_eq!(evidence["standalone"]["status"], "not-run");
    let labeled = check(&module, &["--compiler", "standalone"], false);
    assert_eq!(labeled["execution"], "unsupported");
    assert_eq!(labeled["artifact_sha256"], evidence["artifact_sha256"]);
    assert_eq!(labeled["cases_checked"], 8);

    let manifest = dir.join("build.json");
    let original_manifest = fs::read_to_string(&manifest).unwrap();
    fs::write(
        &manifest,
        original_manifest.replace("gilt-js-v2", "gilt-js-v1"),
    )
    .unwrap();
    let obsolete = check(&module, &[], false);
    assert_eq!(obsolete["execution"], "failed");
    fs::write(&manifest, original_manifest).unwrap();

    let original = fs::read_to_string(&module).unwrap();
    for (change, field, input) in [
        (
            "sender: BigInt(Number(result.sender))",
            "sender",
            "9007199254740994",
        ),
        ("accepted: true", "accepted", "70"),
    ] {
        let changed = original.replace(
            "export { f_transfer as transfer };",
            &format!(
                "export function transfer(...args) {{
                    const result = f_transfer(...args);
                    return {{ ...result, {change} }};
                }}"
            ),
        );
        fs::write(&module, changed).unwrap();
        let failure = check(&module, &[], false);
        assert_eq!(failure["execution"], "failed");
        assert_ne!(failure["artifact_sha256"], evidence["artifact_sha256"]);
        assert_eq!(failure["counterexample"]["input"][0], input);
        assert_eq!(failure["counterexample"]["field"], field);
    }
}
