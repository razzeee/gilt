#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::Command};

const SOURCE: &str = "examples/transfer_result.gilt";

fn release(dir: &Path) -> Command {
    build_release(dir, Path::new(SOURCE))
}

fn build_release(dir: &Path, source: &Path) -> Command {
    let mut command = Command::new("python3");
    command
        .args([
            "scripts/release_transfer.py",
            "--gilt",
            env!("CARGO_BIN_EXE_gilt"),
            "--source",
        ])
        .arg(source)
        .arg("--input")
        .arg(dir)
        .arg("--out")
        .arg(dir.join("release"));
    for (name, emit) in [("native", "sharedlib"), ("modules", "module")] {
        let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .arg("runtime")
            .arg(source)
            .args(["--emit", emit, "--out"])
            .arg(dir.join(name))
            .output()
            .unwrap();
        assert!(build.status.success(), "{build:?}");
        let manifest = fs::read(dir.join(name).join("build.json")).unwrap();
        command
            .arg(format!("--{name}-sha256"))
            .arg(format!("{:x}", Sha256::digest(manifest)));
    }
    command
}

#[test]
#[ignore = "requires GCC, Node, Z3 and Python"]
fn passing_samples_cannot_replace_the_proof() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let source = dir.join("bad.gilt");
    fs::write(
        &source,
        fs::read_to_string(SOURCE)
            .unwrap()
            .replace("amount > 0", "amount > 0 && amount != 42"),
    )
    .unwrap();
    let result = build_release(dir, &source)
        .args(["--require", "web=execution,source_proof", "--json"])
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1), "{result:?}");
    let report: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["targets"]["web"]["execution"], "passed");
    assert_eq!(report["targets"]["web"]["source_proof"], "failed");
    assert_eq!(
        report["proof"]["diagnostics"][0]["counterexample"]["amount"],
        42
    );
    assert!(!dir.join("release").exists());
}

#[test]
#[ignore = "requires GCC, Node, Z3 and Python"]
fn replay_requires_the_actual_transfer_obligation() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let baseline = dir.join("baseline.json");
    let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .args(["baseline", SOURCE, "--out"])
        .arg(&baseline)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let result = release(dir)
        .args([
            "--require",
            "wasm=execution,certificate_replay",
            "--json",
            "--baseline",
        ])
        .arg(baseline)
        .arg("--certificate")
        .arg(dir.join("proof"))
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1), "{result:?}");
    let report: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["targets"]["wasm"]["execution"], "passed");
    assert_eq!(
        report["targets"]["wasm"]["certificate_replay"],
        "unsupported"
    );
    assert_eq!(report["replay"]["checker"], "boolean-split-v1");
    assert_eq!(report["replay"]["diagnostic"]["code"], "unsupported");
    assert!(!dir.join("release").exists());
}

#[test]
#[ignore = "requires GCC and Python"]
fn missing_stale_unsupported_and_timed_out_checks_preserve_outputs() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let command = release(dir);
    fs::create_dir(dir.join("release")).unwrap();
    let previous = dir.join("release/program.mjs");
    fs::write(&previous, "previous").unwrap();
    for (policy, extra, reason) in [
        (
            "web=execution,translation_validation",
            vec![],
            "unsupported",
        ),
        ("web=execution", vec!["--timeout-ms", "0"], "timed out"),
        ("web=execution", vec![], "mismatched"),
        ("web=execution", vec![], "build.json"),
    ] {
        let manifest = dir.join("modules/build.json");
        if reason == "mismatched" {
            fs::write(&manifest, "{}").unwrap();
        } else if reason == "build.json" {
            fs::remove_file(manifest).unwrap();
        }
        let result = Command::new(command.get_program())
            .args(command.get_args())
            .args(["--require", policy, "--json"])
            .args(extra)
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(1), "{result:?}");
        let report: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert!(
            report["error"].as_str().unwrap().contains(reason),
            "{report}"
        );
        assert_eq!(report["status"], "blocked");
        assert_eq!(fs::read_to_string(&previous).unwrap(), "previous");
    }
}

#[test]
#[ignore = "requires GCC, Node, Z3 and Python"]
fn release_publishes_only_checked_bytes() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let result = release(dir)
        .args([
            "--require",
            "native=execution,source_proof",
            "--require",
            "web=execution",
            "--require",
            "wasm=execution",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(0), "{result:?}");
    let report: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["status"], "published");
    assert_eq!(report["targets"]["native"]["source_proof"], "passed");
    assert_eq!(report["targets"]["web"]["source_proof"], "not-run");
    assert_eq!(report["proof"]["status"], "passed");
    for (target, path, entry) in [
        ("native", "libprogram.so", "gilt_v2_transfer"),
        ("web", "program.mjs", "transfer"),
        ("wasm", "program.wasm", "transfer"),
    ] {
        let bytes = fs::read(dir.join("release").join(path)).unwrap();
        let evidence = &report["targets"][target];
        assert_eq!(
            evidence["artifact_sha256"],
            format!("{:x}", Sha256::digest(bytes))
        );
        assert_eq!(evidence["entry_point"], entry);
        assert_eq!(evidence["execution"], "passed");
        assert_eq!(evidence["coverage"], "sampled");
        assert_eq!(evidence["certificate_replay"], "not-run");
        assert_eq!(evidence["translation_validation"], "not-run");
    }
}

#[test]
#[ignore = "requires GCC, Node and Python"]
fn release_formats_agree_and_an_artifact_swap_blocks_all_targets() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let mut command = release(dir);
    command.args([
        "--require",
        "native=execution",
        "--require",
        "web=execution",
    ]);
    for (status, code) in [("published", 0), ("blocked", 1)] {
        let mut machine = None;
        for format in ["--json", "--jsonl", "human"] {
            let mut run = Command::new(command.get_program());
            run.args(command.get_args());
            if format != "human" {
                run.arg(format);
            }
            let result = run.output().unwrap();
            assert_eq!(result.status.code(), Some(code), "{result:?}");
            let text = String::from_utf8(result.stdout).unwrap();
            if format == "human" {
                assert!(text.contains(&format!("release: {status}")), "{text}");
                assert!(text.contains("native gilt_v2_transfer"));
                assert!(text.contains("web transfer"));
                assert!(text.contains("source_proof: not-run"));
            } else {
                let report: Value = serde_json::from_str(&text).unwrap();
                assert_eq!(report["status"], status);
                assert_eq!(report["targets"]["native"]["execution"], "passed");
                if format == "--jsonl" {
                    assert_eq!(text.lines().count(), 1);
                    assert_eq!(machine.as_ref(), Some(&report));
                }
                machine = Some(report);
            }
            if code == 0 {
                assert!(!dir.join("release/program.wasm").exists());
                fs::remove_dir_all(dir.join("release")).unwrap();
            } else {
                assert!(!dir.join("release").exists());
            }
        }
        if code == 0 {
            let module = dir.join("modules/program.mjs");
            let original = fs::read_to_string(&module).unwrap();
            fs::write(module, format!("{original}\n")).unwrap();
        }
    }
}
