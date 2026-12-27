#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::Command};

fn build(dir: &Path, source: &str, reviewed: &str) -> Value {
    fs::write(dir.join("policy.gilt"), source).unwrap();
    let trusted = gilt::baseline::snapshot(&gilt::syntax::parse(reviewed).unwrap());
    fs::write(
        dir.join("trusted.json"),
        serde_json::to_vec(&trusted).unwrap(),
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir)
        .args([
            "build",
            "policy.gilt",
            "--baseline",
            "trusted.json",
            "--backend",
            "direct",
            "--out",
            "app",
            "--require-translation-validation",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["source_proof"]["status"], "passed");
    let artifact = &report["artifacts"][0];
    assert_eq!(artifact["translation_validation"], "passed");
    assert_eq!(artifact["certificate_replay"], "not-run");
    assert_eq!(artifact["execution"], "not-run");
    assert_eq!(
        artifact["inputs_checked"],
        "340282366920938463463374607431768211456"
    );
    report
}

#[test]
fn option_detects_reversed_arms_and_changed_payload_without_a_solver() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = "fn get(x: Option<u8>) -> Result<u8, u64> { match x { None => Err(42), Some(n) => Ok(n) } }";
    fs::write(dir.join("policy.gilt"), source).unwrap();
    let mut program = gilt::syntax::parse(source).unwrap();
    gilt::engine::validate(&mut program).unwrap();
    let elf = gilt::runtime::direct(&program).unwrap();
    let validate = |elf: &[u8], success| {
        fs::write(dir.join("program"), elf).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .env("GILT_Z3", dir.join("absent"))
            .args(["validate-translation", "policy.gilt", "program"])
            .output()
            .unwrap();
        assert_eq!(out.status.success(), success, "{out:?}");
        let report = serde_json::from_slice::<Value>(&out.stdout).unwrap();
        assert_eq!(report["translation_checker"], "linux-x86-64-tagged-v1");
        assert!(report["translation_trust"].to_string().contains("decimal"));
        assert!(report.get("translation_timeout_ms").is_some());
        report
    };
    assert_eq!(
        validate(&elf, true)["payload_max_by_tag"],
        serde_json::json!([0, 255])
    );
    for (pattern, offset, byte, actual) in [
        (&[0x48, 0xb8, 42][..], 2, 43, "1 43\n"),
        (&[0x58, 0x85, 0xc0, 0x0f, 0x84][..], 4, 0x85, "0 0\n"),
    ] {
        let mut bytes = elf.clone();
        let at = bytes
            .windows(pattern.len())
            .rposition(|w| w == pattern)
            .unwrap();
        bytes[at + offset] = byte;
        let report = validate(&bytes, false);
        assert_eq!(report["translation_validation"], "failed", "{report}");
        assert_eq!(report["input"], serde_json::json!([0, 0]));
        assert_eq!(report["expected"], "1 42\n");
        assert_eq!(report["actual"], actual);
    }
}

fn execute(dir: &Path, record: &str, exit: i32, stdout: &str) {
    let input = dir.join("input");
    fs::write(&input, format!("0 {record}\n")).unwrap();
    let out = Command::new(dir.join("app/program"))
        .stdin(fs::File::open(input).unwrap())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(exit), "{record}");
    assert_eq!(out.stdout, stdout.as_bytes(), "{record}");
}

#[test]
#[ignore = "requires Z3"]
fn option_checks_absent_payload_and_returns_both_words() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    build(
        dir,
        "fn pick(x: Option<u64>) -> Option<u64> { match x { None => None, Some(n) => Some(n) } }",
        "fn pick(x: Option<u64>) -> Option<u64> { None }",
    );
    execute(dir, "0 0", 0, "0 0\n");
    execute(dir, "1 18446744073709551615", 0, "1 18446744073709551615\n");
    execute(dir, "0 1", 4, "");
    execute(dir, "2 0", 4, "");
    let out = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir)
        .args([
            "build",
            "policy.gilt",
            "--baseline",
            "trusted.json",
            "--backend",
            "direct",
            "--out",
            "expired",
            "--require-translation-validation",
            "--translation-timeout-ms",
            "0",
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        report["artifacts"][0]["translation_validation"],
        "timed-out"
    );
    assert!(!dir.join("expired").exists());
    execute(dir, "1 7", 0, "1 7\n");
}

#[test]
#[ignore = "requires Z3"]
fn mixed_result_checks_the_selected_width_and_the_final_exit() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = "fn flip(x: Result<u8, u64>) -> Result<u64, u8> { match x { Err(n) => Ok(n), Ok(b) => Err(b) } }";
    let mut build = build(
        dir,
        source,
        "fn flip(x: Result<u8, u64>) -> Result<u64, u8> { Ok(0) }",
    );
    for b in 0..=255 {
        execute(dir, &format!("0 {b}"), 0, &format!("1 {b}\n"));
    }
    execute(dir, "1 0", 0, "0 0\n");
    execute(dir, "1 256", 0, "0 256\n");
    execute(dir, "1 18446744073709551615", 0, "0 18446744073709551615\n");
    for bad in ["2 0", "4294967296 0", "0 256", "0 18446744073709551615"] {
        execute(dir, bad, 4, "");
    }
    let path = dir.join("app/program");
    let elf = fs::read(&path).unwrap();
    let mut mutate = |pattern: &[u8], offset: usize, byte: u8, status: &str| {
        let mut bytes = elf.clone();
        let at = bytes
            .windows(pattern.len())
            .position(|w| w == pattern)
            .unwrap();
        bytes[at + offset] = byte;
        fs::write(&path, &bytes).unwrap();
        let digest = format!("{:x}", Sha256::digest(&bytes));
        build["artifacts"][0]["sha256"] = digest.clone().into();
        fs::write(
            dir.join("app/build.json"),
            serde_json::to_vec(&build).unwrap(),
        )
        .unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args(["validate-translation", "policy.gilt", "app/program"])
            .output()
            .unwrap();
        assert!(!out.status.success());
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(report["sha256"], digest);
        assert_eq!(report["translation_validation"], status, "{report}");
        for field in ["source_proof", "execution", "certificate_replay"] {
            assert_eq!(report[field], "not-run");
        }
        if status == "failed" {
            let record = format!("{} {}", report["input"][0], report["input"][1]);
            execute(
                dir,
                &record,
                report["exit"].as_i64().unwrap() as i32,
                report["actual"].as_str().unwrap(),
            );
        }
        report
    };
    let bad = mutate(&[0x48, 0x81, 0xfb, 255, 0, 0, 0], 4, 1, "failed");
    assert_eq!(bad["input"], serde_json::json!([0, 256]));
    assert_eq!(bad["expected_exit"], 4);
    assert_eq!(bad["actual"], "1 256\n");
    let tag = mutate(&[0x48, 0x81, 0xfb, 1, 0, 0, 0], 3, 2, "failed");
    assert_eq!(tag["input"], serde_json::json!([2, 0]));
    assert_eq!(tag["expected_exit"], 4);
    let exit = mutate(&[0xbd, 4, 0, 0, 0, 0xe9], 1, 3, "failed");
    assert_eq!(exit["exit"], 3);
    assert_eq!(exit["expected_exit"], 4);
    let result = mutate(&[0x48, 0xb8, 0], 2, 1, "failed");
    assert_eq!(result["expected"], "0 0\n");
    assert_eq!(result["actual"], "1 0\n");
    assert_eq!(result["expression"]["start"], source.find("Ok(n)").unwrap());
    mutate(&[0x58, 0x41, 0x58, 0xc9], 3, 0x90, "unsupported");
}
