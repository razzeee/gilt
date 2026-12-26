use serde_json::Value;
use std::{fs, path::Path, process::Command};

fn read_profile(dir: &Path) -> Value {
    let files = fs::read_dir(dir)
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(files.len(), 1);
    serde_json::from_slice(&fs::read(files[0].path()).unwrap()).unwrap()
}

#[test]
fn profile_is_separate_and_preserves_output_and_exit_status() {
    let dir = tempfile::tempdir().unwrap();
    let run = |profile: bool| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_gilt"));
        cmd.env_remove("PROOF_PROFILE").env_remove("GILT_PROFILE");
        if profile {
            cmd.env("GILT_PROFILE", dir.path());
        }
        cmd.args(["test", "bootstrap/lexer.proof", "--json"])
            .output()
            .unwrap()
    };
    let plain = run(false);
    assert!(plain.status.success());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    let profiled = run(true);
    assert_eq!(plain.status, profiled.status);
    assert_eq!(plain.stdout, profiled.stdout);
    assert_eq!(plain.stderr, profiled.stderr);
    let p = read_profile(dir.path());
    assert_eq!(p["schema_version"], 1);
    assert_eq!(p["tool"], "gilt");
    assert_eq!(p["passed"], true);
    for name in ["parse", "typecheck", "exhaustive.verify", "test"] {
        assert_eq!(p["measurements"]["stages"][name]["calls"], 1);
    }
}

#[test]
fn failed_web_build_is_profiled_without_publishing() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("invalid.mjs");
    let run = Command::new(env!("CARGO_BIN_EXE_gilt-web"))
        .env("GILT_PROFILE", dir.path())
        .args([
            "build",
            "examples/browser-search/transitions.vts",
            "examples/browser-search/policy.contracts.json",
        ])
        .arg(&output)
        .output()
        .unwrap();
    assert_eq!(run.status.code(), Some(1));
    assert!(!output.exists());
    let p = read_profile(dir.path());
    assert_eq!(p["passed"], false);
    assert_eq!(p["tool"], "gilt-web");
    assert_eq!(p["measurements"]["stages"]["web.baseline"]["calls"], 1);
    assert!(p["measurements"]["stages"]["web.publish"].is_null());
}

#[test]
#[ignore = "requires Z3"]
fn solver_profile_matches_proof_report() {
    let dir = tempfile::tempdir().unwrap();
    let run = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .env_remove("GILT_PROFILE")
        .env("PROOF_PROFILE", dir.path())
        .args(["prove", "examples/transfer.proof", "--json"])
        .output()
        .unwrap();
    assert!(run.status.success());
    let report: Value = serde_json::from_slice(&run.stdout).unwrap();
    let p = read_profile(dir.path());
    let m = &p["measurements"];
    assert!(m["stages"].get("proof.function").is_none());
    assert!(
        m["stages"]["proof.total"]["elapsed_ns"].as_u64().unwrap()
            >= m["stages"]["proof.solve"]["elapsed_ns"].as_u64().unwrap()
    );
    assert_eq!(
        m["counters"]["proof.solver_queries"],
        report["solver_queries"]
    );
    assert_eq!(m["counters"]["proof.cache_hits"], report["cache_hits"]);
    assert_eq!(m["stages"]["proof.solve"]["calls"], 4);
    assert_eq!(report["solver_queries"], 8);
    assert_eq!(m["functions"].as_object().unwrap().len(), 4);
    assert_eq!(m["counters"]["tests"], 7);
}
