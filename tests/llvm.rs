use std::{fs, process::Command};

#[test]
fn missing_clang_stops_the_llvm_build() {
    let temp = tempfile::tempdir().unwrap();
    let build = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(temp.path())
            .env("PATH", temp.path())
            .arg("build")
            .args(args)
            .output()
            .unwrap()
    };
    let result = build(&[
        "input.gilt",
        "--backend",
        "llvm",
        "--baseline",
        "trusted.json",
        "--out",
        "app",
    ]);
    assert_eq!(result.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("native llvm: missing clang"),
        "{result:?}"
    );
    assert!(!temp.path().join("app").exists());
    let list = build(&["--list-targets"]);
    assert!(String::from_utf8_lossy(&list.stdout).contains("native exe llvm missing clang"));
}

#[test]
#[ignore = "requires Z3 and Clang"]
fn optimized_byte_function_matches_every_input() {
    let temp = tempfile::tempdir().unwrap();
    let gilt = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_gilt"));
        command.current_dir(temp.path());
        command
    };
    fs::write(
        temp.path().join("scale.gilt"),
        "fn scale(x: u8) -> u8 ensures result <= 251; { 251 - (x % 126) * 2 }",
    )
    .unwrap();
    let baseline = gilt()
        .args(["baseline", "scale.gilt", "--out", "trusted.json"])
        .output()
        .unwrap();
    assert!(baseline.status.success(), "{baseline:?}");
    let build = gilt()
        .args([
            "build",
            "scale.gilt",
            "--baseline",
            "trusted.json",
            "--backend",
            "llvm",
            "--out",
            "app",
        ])
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    let report: serde_json::Value = serde_json::from_slice(&build.stdout).unwrap();
    assert_eq!(report["artifacts"][0]["backend"], "llvm");
    assert_eq!(report["artifacts"][0]["execution"], "not-run");
    let run = |input: String| {
        let path = temp.path().join("input");
        fs::write(&path, input).unwrap();
        Command::new(temp.path().join("app/program"))
            .stdin(fs::File::open(path).unwrap())
            .output()
            .unwrap()
    };
    let output = run((0..256).map(|x| format!("0 {x}\n")).collect());
    assert!(output.status.success());
    let expected: String = (0..=125)
        .rev()
        .cycle()
        .take(256)
        .map(|x| format!("{}\n", 2 * x + 1))
        .collect();
    assert_eq!(output.stdout, expected.as_bytes());
    for bad in ["0 256", "0", "1 0", "0 -1"] {
        assert_eq!(run(bad.into()).status.code(), Some(4));
    }
}
