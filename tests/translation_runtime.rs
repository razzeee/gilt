#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::Command};

const SOURCE: &str = "program {
    let n = arg(1);
    let a[4];
    let i = 0;
    while i < n {
        a[i] = i + 1;
        i = i + 1;
    }
    assert(i == n);
    print(a[3]);
}";

fn run(dir: &Path, args: &[&str], success: bool) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(out.status.success(), success, "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}

fn build(source: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("loop.gilt"), source).unwrap();
    run(
        dir.path(),
        &[
            "runtime",
            "loop.gilt",
            "--backend",
            "direct",
            "--out",
            "app",
        ],
        true,
    );
    dir
}

fn validate(dir: &Path, success: bool) -> Value {
    run(
        dir,
        &["validate-translation", "loop.gilt", "app/program"],
        success,
    )
}

fn mutate(dir: &Path, bytes: &[u8], offset: usize, value: u8) -> Value {
    let path = dir.join("app/program");
    let mut elf = fs::read(&path).unwrap();
    let at = elf.windows(bytes.len()).rposition(|w| w == bytes).unwrap();
    elf[at + offset] = value;
    fs::write(&path, &elf).unwrap();
    let digest = format!("{:x}", Sha256::digest(&elf));
    let manifest = dir.join("app/build.json");
    let mut build: Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    build["artifacts"][0]["sha256"] = digest.clone().into();
    let refreshed = serde_json::to_vec(&build).unwrap();
    fs::write(&manifest, &refreshed).unwrap();
    let report = validate(dir, false);
    assert_eq!(report["sha256"], digest);
    assert_eq!(report["source_sha256"], build["source_sha256"]);
    assert_eq!(fs::read(manifest).unwrap(), refreshed);
    report
}

#[test]
fn malformed_program_keeps_the_parser_diagnostic() {
    let dir = build(SOURCE);
    let bad = SOURCE.replace("print(a[3])", "print(missing)");
    fs::write(dir.path().join("loop.gilt"), &bad).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir.path())
        .args(["validate-translation", "loop.gilt", "app/program"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        report["diagnostic"]["start"],
        bad.find("missing").unwrap(),
        "{report}"
    );
    assert!(report["reason"].as_str().unwrap().contains("missing"));
    assert_eq!(
        String::from_utf8(output.stderr).unwrap().trim(),
        report["reason"]
    );
}

#[test]
fn locates_the_first_changed_print_before_later_statements() {
    let source = SOURCE.replace("print(a[3]);", "print(i); print(17); print(n); i = 0;");
    let dir = build(&source);
    let report = mutate(dir.path(), &[0x48, 0xb8, 17], 2, 18);
    assert_eq!(report["expected"], "0\n17\n0\n");
    assert_eq!(
        report["expression"]["start"],
        source.find("print(17)").unwrap()
    );
}

#[test]
fn unchecked_write_past_the_array_fails_even_when_stdout_matches() {
    let dir = build(SOURCE);
    let report = mutate(dir.path(), &[0x48, 0x89, 0x14, 0xc5, 0, 0, 0x42, 0], 4, 32);
    assert_eq!(report["translation_validation"], "failed", "{report}");
    assert_eq!(report["reason"], "out-of-bounds array write");
    assert_eq!(report["input"], 1);
    assert_eq!(report["expression"]["start"], SOURCE.find("a[i]").unwrap());
    assert_eq!(report["address"], 0x420020);
    let out = Command::new(dir.path().join("app/program"))
        .arg("1")
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout, b"0\n");
}

#[test]
fn reaching_a_fifth_iteration_is_incomplete_before_the_store() {
    let fixed = SOURCE.replace("i < n", "i < 4").replace("i == n", "i == 4");
    let dir = build(&fixed);
    validate(dir.path(), true);
    let report = mutate(
        dir.path(),
        &[
            0x48, 0xb8, 4, 0, 0, 0, 0, 0, 0, 0, 0x50, 0x59, 0x58, 0x48, 0x39, 0xc8, 0x0f, 0x92,
        ],
        2,
        5,
    );
    assert_eq!(report["translation_validation"], "incomplete", "{report}");
    assert_eq!(report["reason"], "machine loop bound exceeded");
    assert_eq!(report["inputs_checked"], 0);
    let dir = build(&SOURCE.replace("i < n", "i < n + 1"));
    let report = validate(dir.path(), false);
    assert_eq!(report["reason"], "source loop bound exceeded");
    assert_eq!(report["input"], 4);
    assert_eq!(report["inputs_checked"], 4);
}

#[test]
fn distinguishes_assertion_failure_from_wrong_output_and_unknown_code() {
    let dir = build(SOURCE);
    let report = mutate(dir.path(), &[0x0f, 0x94, 0xc0], 1, 0x95);
    assert_eq!(report["translation_validation"], "failed");
    assert_eq!(report["exit"], 2);
    assert_eq!(report["expected_exit"], 0);
    assert_eq!(
        report["expression"]["start"],
        SOURCE.find("assert").unwrap()
    );
    let dir = build(SOURCE);
    let report = mutate(
        dir.path(),
        &[0x48, 0xb8, 3, 0, 0, 0, 0, 0, 0, 0, 0x50],
        2,
        0,
    );
    assert_eq!(report["translation_validation"], "failed");
    assert_eq!(report["input"], 1);
    assert_eq!(report["expected"], "0\n");
    assert_eq!(report["actual"], "1\n");
    let dir = build(SOURCE);
    let report = mutate(dir.path(), &[0x0f, 0x94, 0xc0], 1, 0xff);
    assert_eq!(report["translation_validation"], "unsupported");
}

#[test]
fn output_and_memory_limits_cannot_pass_as_complete() {
    for (source, reason) in [
        (
            SOURCE.replace("print(a[3]);", "print(18446744073709551615); print(a[3]);"),
            "source output bound exceeded",
        ),
        (
            SOURCE.replace("a[4]", "a[9]"),
            "source memory bound exceeded",
        ),
    ] {
        let dir = build(&source);
        let report = validate(dir.path(), false);
        assert_eq!(report["translation_validation"], "incomplete", "{report}");
        assert_eq!(report["reason"], reason);
    }
}

#[test]
fn checks_every_bounded_argument_against_the_final_program() {
    let dir = build(SOURCE);
    for (n, expected) in ["0\n", "0\n", "0\n", "0\n", "4\n"].iter().enumerate() {
        let out = Command::new(dir.path().join("app/program"))
            .arg(n.to_string())
            .output()
            .unwrap();
        assert!(out.status.success());
        assert_eq!(out.stdout, expected.as_bytes());
    }
    let report = validate(dir.path(), true);
    assert_eq!(report["translation_validation"], "passed");
    assert_eq!(report["inputs_checked"], 5);
    assert_eq!(report["bounds"]["arg1"], json!([0, 4]));
    for key in ["source_proof", "certificate_replay", "execution"] {
        assert_eq!(report[key], "not-run");
    }
}
