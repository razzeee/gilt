#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use serde_json::Value;
use std::{fs, path::Path, process::Command};

const SOURCE: &str = include_str!("../examples/transfer_result.gilt");

fn build(dir: &Path, source: &str) {
    fs::write(dir.join("transfer.gilt"), source).unwrap();
    let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir)
        .args([
            "runtime",
            "transfer.gilt",
            "--emit",
            "sharedlib",
            "--out",
            "lib",
        ])
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
}

fn check(dir: &Path, code: i32) -> Value {
    let result = Command::new("python3")
        .arg("scripts/check_transfer_native.py")
        .arg(dir.join("lib/libprogram.so"))
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(code), "{result:?}");
    serde_json::from_slice(&result.stdout).unwrap()
}

#[test]
#[ignore = "requires GCC and Python"]
fn native_samples_identify_the_runtime_library_and_coverage() {
    let dir = tempfile::tempdir().unwrap();
    build(dir.path(), SOURCE);
    let evidence = check(dir.path(), 0);
    let report: Value =
        serde_json::from_slice(&fs::read(dir.path().join("lib/build.json")).unwrap()).unwrap();
    assert_eq!(
        evidence["artifact_sha256"],
        report["artifacts"][0]["sha256"]
    );
    assert_eq!(evidence["compiler_sha256"], report["compiler_sha256"]);
    assert_eq!(evidence["source_sha256"], report["source_sha256"]);
    assert_eq!(evidence["target"], "native");
    assert_eq!(evidence["entry_point"], "gilt_v2_transfer");
    assert_eq!(evidence["execution"], "passed");
    assert_eq!(evidence["translation_validation"], "not-run");
    assert_eq!(evidence["standalone"], "unsupported");
    assert_eq!(evidence["cases_checked"], 9);
}

#[test]
#[ignore = "requires GCC and Python"]
fn unchanged_samples_catch_a_missing_credit_and_reject_a_swapped_library() {
    let good = tempfile::tempdir().unwrap();
    let faulty = tempfile::tempdir().unwrap();
    build(good.path(), SOURCE);
    build(
        faulty.path(),
        &SOURCE.replace("(recipient + amount)", "recipient"),
    );
    let passed = check(good.path(), 0);
    let failed = check(faulty.path(), 1);
    assert_eq!(failed["checker_sha256"], passed["checker_sha256"]);
    assert_ne!(failed["artifact_sha256"], passed["artifact_sha256"]);
    assert_eq!(failed["execution"], "failed");
    assert_eq!(failed["input"], serde_json::json!([100, 20, 30, 1]));
    assert_eq!(failed["expected"], serde_json::json!([70, 50, 1]));
    assert_eq!(failed["actual"], serde_json::json!([70, 20, 1]));
    fs::copy(
        faulty.path().join("lib/libprogram.so"),
        good.path().join("lib/libprogram.so"),
    )
    .unwrap();
    let stale = check(good.path(), 2);
    assert_eq!(stale["execution"], "not-run");
    assert_eq!(stale["cases_checked"], 0);
    assert_eq!(stale["artifact_sha256"], failed["artifact_sha256"]);
}
