use std::{fs, process::Command};

const SOURCE: &str = include_str!("../examples/transfer_result.gilt");

fn check(source: &str, success: bool) -> serde_json::Value {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("transfer.gilt"), source).unwrap();
    let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir.path())
        .args([
            "runtime",
            "transfer.gilt",
            "--emit",
            "module",
            "--out",
            "out",
        ])
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    let manifest: serde_json::Value = serde_json::from_slice(&build.stdout).unwrap();
    let result = Command::new("python3")
        .arg("scripts/check_transfer_wasm.py")
        .arg(dir.path().join("out/program.wasm"))
        .output()
        .unwrap();
    assert_eq!(result.status.success(), success, "{result:?}");
    let evidence: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    let wasm = manifest["artifacts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["target"] == "wasm")
        .unwrap();
    assert_eq!(evidence["artifact_sha256"], wasm["sha256"]);
    assert_eq!(evidence["compiler_sha256"], manifest["compiler_sha256"]);
    evidence
}

#[test]
fn sample_transfer_module() {
    let report = check(SOURCE, true);
    assert_eq!(report["target"], "wasm");
    assert_eq!(report["entry_point"], "transfer");
    assert_eq!(report["execution"], "passed");
    assert_eq!(report["cases_checked"], 8);
    assert_eq!(report["source_proof"], "not-run");
    assert_eq!(report["translation_validation"], "not-run");
    assert_eq!(report["standalone"], "unsupported");
}

#[test]
fn reject_extra_result_slot_even_if_the_first_three_match() {
    let extra = SOURCE
        .replace("accepted: bool,", "accepted: bool, extra: bool,")
        .replace("accepted: true", "accepted: true, extra: false")
        .replace("accepted: false", "accepted: false, extra: false");
    let report = check(&extra, false);
    assert_eq!(report["error"], "unsupported Wasm transfer layout");
    assert_eq!(report["cases_checked"], 0);
}

#[test]
fn reject_swapped_balances_and_false_acceptance_flag() {
    let swapped = SOURCE.replace(
        "sender: u64,\n    recipient: u64,",
        "recipient: u64,\n    sender: u64,",
    );
    let refused = SOURCE.replace("accepted: true", "accepted: false");
    for (source, actual) in [
        (swapped, serde_json::json!(["50", "70", 1])),
        (refused, serde_json::json!(["70", "50", 0])),
    ] {
        let report = check(&source, false);
        assert_eq!(
            report["input"],
            serde_json::json!(["100", "20", "30", true])
        );
        assert_eq!(report["expected"], serde_json::json!(["70", "50", 1]));
        assert_eq!(report["actual"], actual);
    }
}
