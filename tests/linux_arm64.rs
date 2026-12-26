use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

const ID: &str = "fn id(x: u8) -> u8 ensures result == x; { x }";
const SCALE: &str = "fn scale(x: u8) -> u8 ensures result == 255 - ((x % 16) * 4 + x / 16); { 255 - x / 16 - 4 * (x % 16) }";
const DEC: &str = "fn dec(x: u8) -> u8 requires x > 0; ensures result == x - 1; { x - 1 }";

fn build(dir: &Path, reviewed: &str, source: &str, options: &[&str]) -> std::process::Output {
    fs::write(dir.join("reviewed.gilt"), reviewed).unwrap();
    fs::write(dir.join("policy.gilt"), source).unwrap();
    let gilt = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_gilt"));
        cmd.current_dir(dir);
        cmd
    };
    let baseline = gilt()
        .args(["baseline", "reviewed.gilt", "--out", "trusted.json"])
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
#[ignore = "requires Z3"]
fn direct_targets_share_one_atomic_publication() {
    for (body, success) in [("x", true), ("0", false)] {
        let temp = tempfile::tempdir().unwrap();
        let output = build(
            temp.path(),
            ID,
            &format!("fn id(x:u8)->u8 ensures result == x; {{ {body} }}"),
            &[
                "--target",
                "linux-arm64",
                "--target",
                "macos-arm64",
                "--backend",
                "direct",
            ],
        );
        assert_eq!(output.status.success(), success, "{output:?}");
        if success {
            for name in ["linux-arm64", "macos-arm64"] {
                assert!(temp.path().join("app").join(name).join("program").is_file());
            }
        } else {
            assert_eq!(output.status.code(), Some(1));
            assert!(!temp.path().join("app").exists());
        }
    }
}

#[test]
#[ignore = "requires Z3 and GCC"]
#[cfg(all(
    target_os = "linux",
    any(target_arch = "aarch64", target_arch = "x86_64")
))]
fn linux_host_alias_builds_once_alone_and_with_native() {
    let arm = cfg!(target_arch = "aarch64");
    let alias = if arm { "linux-arm64" } else { "linux-x86_64" };
    for (options, target, backend) in [
        (
            vec!["--target", alias],
            if arm { alias } else { "native" },
            if arm { "direct" } else { "c" },
        ),
        (vec!["--target", alias, "--target", "native"], "native", "c"),
        (
            vec![
                "--target",
                "native",
                "--target",
                alias,
                "--backend",
                "direct",
            ],
            if arm { alias } else { "native" },
            "direct",
        ),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let result = build(
            temp.path(),
            ID,
            "fn id(x:u8)->u8 ensures result==x; {x}",
            &options,
        );
        assert!(result.status.success(), "{result:?}");
        let report: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(report["targets"], json!([target]));
        assert_eq!(report["artifacts"].as_array().unwrap().len(), 1);
        assert_eq!(report["artifacts"][0]["backend"], backend);
        let input = temp.path().join("input");
        fs::write(&input, "0 42\n").unwrap();
        let output = Command::new(temp.path().join("app/program"))
            .stdin(fs::File::open(input).unwrap())
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, b"42\n");
    }
}

#[test]
#[ignore = "requires Z3 and GCC"]
fn all_publishes_each_platform_once() {
    let temp = tempfile::tempdir().unwrap();
    let output = build(
        temp.path(),
        ID,
        "fn id(x: u8) -> u8 ensures result == x; { x }",
        &["--target", "all"],
    );
    assert!(output.status.success(), "{output:?}");
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let host = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "aarch64") => "linux-arm64",
        ("macos", "aarch64") => "macos-arm64",
        ("macos", "x86_64") => "macos-x86_64",
        ("windows", "x86_64") => "windows-x86_64",
        ("windows", "aarch64") => "windows-arm64",
        _ => "",
    };
    let mut expected = vec![
        "native",
        "web",
        "wasm",
        "linux-arm64",
        "macos-arm64",
        "macos-x86_64",
        "windows-x86_64",
        "windows-arm64",
    ];
    expected.retain(|name| *name != host);
    assert_eq!(report["targets"], json!(expected));
    assert_eq!(
        report["artifacts"].as_array().unwrap().len(),
        expected.len()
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
    for target in [
        "linux-arm64",
        "macos-arm64",
        "macos-x86_64",
        "windows-x86_64",
        "windows-arm64",
    ] {
        let file = if target.starts_with("windows") {
            "program.exe"
        } else {
            "program"
        };
        assert_eq!(
            dir.join(target).join(file).is_file(),
            target != host,
            "{target}"
        );
    }
    #[cfg(all(
        target_os = "linux",
        any(target_arch = "aarch64", target_arch = "x86_64")
    ))]
    {
        let alias = if cfg!(target_arch = "aarch64") {
            "linux-arm64"
        } else {
            "linux-x86_64"
        };
        let other = tempfile::tempdir().unwrap();
        let result = build(
            other.path(),
            ID,
            "fn id(x:u8)->u8 ensures result==x; {x}",
            &["--target", "all", "--target", alias],
        );
        assert!(result.status.success(), "{result:?}");
        let combined: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(combined["targets"], report["targets"]);
        assert_eq!(
            combined["artifacts"].as_array().unwrap().len(),
            expected.len()
        );
    }
}

#[test]
#[ignore = "requires Z3"]
fn arm64_rejects_preconditions_before_publishing() {
    let temp = tempfile::tempdir().unwrap();
    let output = build(
        temp.path(),
        DEC,
        "fn dec(x: u8) -> u8 requires x > 0; ensures result == x - 1; { x - 1 }",
        &["--target", "web", "--target", "linux-arm64"],
    );
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("no preconditions"));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("`dec` at bytes 29..34"),
        "{output:?}"
    );
    assert!(!temp.path().join("app").exists());
}

#[test]
#[ignore = "requires Z3, readelf and native Linux ARM64 or GILT_QEMU_AARCH64"]
fn byte_stream_cross_build_and_available_execution() {
    check_stream(ID, "fn id(x: u8) -> u8 ensures result == x; { x }", |x| x);
}

#[test]
#[ignore = "requires Z3, readelf and native Linux ARM64 or GILT_QEMU_AARCH64"]
fn byte_arithmetic_cross_build_and_available_execution() {
    check_stream(
        SCALE,
        "fn scale(x: u8) -> u8 ensures result == 255 - ((x % 16) * 4 + x / 16); { 255 - ((x % 16) * 4 + x / 16) }",
        |x| 255 - ((x & 15) << 2) - (x >> 4),
    );
}

fn check_stream(reviewed: &str, source: &str, oracle: fn(u8) -> u8) {
    let runner = std::env::var_os("GILT_QEMU_AARCH64");
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let build = build(
        dir,
        reviewed,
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
    let elf = Command::new("readelf")
        .args(["-h", "-l"])
        .arg(&program)
        .output()
        .unwrap();
    assert!(elf.status.success());
    let headers = String::from_utf8(elf.stdout).unwrap();
    assert!(headers.contains("AArch64") && !headers.contains("INTERP"));
    if runner.is_none() && !cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        println!(
            "{}",
            json!({"target":"linux-arm64","sha256":artifact["sha256"],"execution":"not-run","status":"unavailable","byte_cases":0})
        );
        return;
    }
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
