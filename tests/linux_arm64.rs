use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn build(dir: &Path, source: &str, options: &[&str]) -> std::process::Output {
    fs::write(dir.join("policy.gilt"), source).unwrap();
    let gilt = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_gilt"));
        cmd.current_dir(dir);
        cmd
    };
    let baseline = gilt()
        .args(["baseline", "policy.gilt", "--out", "trusted.json"])
        .output()
        .unwrap();
    assert!(baseline.status.success(), "{baseline:?}");
    gilt()
        .args(["build", "policy.gilt", "--baseline", "trusted.json"])
        .args(options)
        .args(["--out", "app"])
        .output()
        .unwrap()
}

#[test]
#[ignore = "requires Z3 and GCC"]
fn all_publishes_separate_host_and_arm64_executables() {
    let temp = tempfile::tempdir().unwrap();
    let output = build(
        temp.path(),
        "fn id(x: u8) -> u8 ensures result == x; { x }",
        &["--target", "all"],
    );
    assert!(output.status.success(), "{output:?}");
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        report["targets"],
        json!([
            "native",
            "web",
            "wasm",
            "linux-arm64",
            "macos-arm64",
            "macos-x86_64",
            "windows-x86_64",
            "windows-arm64"
        ])
    );
    let dir = temp.path().join("app");
    for artifact in report["artifacts"].as_array().unwrap() {
        let file = dir.join(artifact["path"].as_str().unwrap());
        assert_eq!(
            artifact["sha256"],
            gilt::baseline::hash(fs::read(file).unwrap())
        );
    }
    assert!(dir.join("program").is_file());
    assert!(dir.join("linux-arm64/program").is_file());
    assert!(dir.join("macos-arm64/program").is_file());
    assert!(dir.join("macos-x86_64/program").is_file());
    assert!(dir.join("windows-x86_64/program.exe").is_file());
    assert!(dir.join("windows-arm64/program.exe").is_file());
}

#[test]
#[ignore = "requires Z3"]
fn arm64_rejects_preconditions_before_publishing() {
    let temp = tempfile::tempdir().unwrap();
    let output = build(
        temp.path(),
        "fn dec(x: u8) -> u8 requires x > 0; ensures result == x - 1; { x - 1 }",
        &["--target", "web", "--target", "linux-arm64"],
    );
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("no preconditions"));
    assert!(!temp.path().join("app").exists());
}

#[test]
#[ignore = "requires Z3, readelf and native Linux ARM64 or GILT_QEMU_AARCH64"]
fn byte_stream_runs_on_linux_arm64() {
    check_stream("fn id(x: u8) -> u8 ensures result == x; { x }", |x| x);
}

#[test]
#[ignore = "requires Z3, readelf and native Linux ARM64 or GILT_QEMU_AARCH64"]
fn byte_arithmetic_runs_on_linux_arm64() {
    check_stream(
        "fn scale(x: u8) -> u8 ensures result == 255 - ((x % 16) * 4 + x / 16); { 255 - ((x % 16) * 4 + x / 16) }",
        |x| 255 - ((x & 15) << 2) - (x >> 4),
    );
}

fn check_stream(source: &str, oracle: fn(u8) -> u8) {
    let runner = std::env::var_os("GILT_QEMU_AARCH64");
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let build = build(
        dir,
        source,
        &[
            "--target",
            "linux-arm64",
            "--backend",
            "direct",
            "--emit",
            "exe",
        ],
    );
    assert!(build.status.success(), "{build:?}");
    let report: Value = serde_json::from_slice(&build.stdout).unwrap();
    let artifact = &report["artifacts"][0];
    assert_eq!(artifact["target"], "linux-arm64");
    assert_eq!(artifact["backend"], "direct");
    assert_eq!(artifact["execution"], "not-run");
    assert_eq!(artifact["translation_validation"], "not-run");
    let program = dir.join("app/program");
    assert_eq!(
        artifact["sha256"],
        gilt::baseline::hash(fs::read(&program).unwrap())
    );
    if runner.is_none() && !cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        eprintln!("ARM64 execution skipped: set GILT_QEMU_AARCH64");
        return;
    }
    let elf = Command::new("readelf")
        .args(["-h", "-l"])
        .arg(&program)
        .output()
        .unwrap();
    assert!(elf.status.success());
    let headers = String::from_utf8(elf.stdout).unwrap();
    assert!(headers.contains("AArch64") && !headers.contains("INTERP"));
    let run = |input: &str| {
        let mut command = if let Some(qemu) = &runner {
            let mut command = Command::new(qemu);
            command.arg(&program);
            command
        } else {
            Command::new(&program)
        };
        fs::write(dir.join("input"), input).unwrap();
        command
            .stdin(fs::File::open(dir.join("input")).unwrap())
            .output()
            .unwrap()
    };
    let input: String = (0..=255).map(|x| format!("0 +{x}\r\n")).collect();
    let expected: String = (0..=255).map(|x| format!("{}\n", oracle(x))).collect();
    let output = run(input.trim_end());
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, expected.as_bytes());
    for invalid in ["0 256", "0 -1", "1 0", "0", "0 +", "0 1x"] {
        let output = run(invalid);
        assert_eq!(output.status.code(), Some(4), "{invalid}");
        assert!(output.stdout.is_empty());
    }
    println!(
        "{}",
        json!({
            "target": artifact["target"], "sha256": artifact["sha256"],
            "execution": if runner.is_some() { "emulated" } else { "native" },
            "runner": runner.as_deref().map(|r| r.to_string_lossy()),
            "byte_cases": 256, "status": "passed"
        })
    );
}
