#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::{fs, os::unix::fs::PermissionsExt, process::Command};

#[test]
fn direct_runner_traps_before_accepting_an_unchanged_measure() {
    let temp = tempfile::tempdir().unwrap();
    let binary = temp.path().join("program");
    let input = temp.path().join("input");
    let mut program = gilt::syntax::parse(
        "fn step(active: bool, n: u8) -> u8 ensures result == n; decreases n;
         { if active { step(false, n) } else { n } }",
    )
    .unwrap();
    gilt::engine::validate(&mut program).unwrap();
    fs::write(&binary, gilt::runtime::direct(&program).unwrap()).unwrap();
    fs::set_permissions(&binary, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(&input, "0 0 42\n0 1 17\n").unwrap();
    let run = Command::new(binary)
        .stdin(fs::File::open(input).unwrap())
        .output()
        .unwrap();
    assert_eq!(run.status.code(), Some(3), "{run:?}");
    assert_eq!(run.stdout, b"42\n");
}

#[test]
#[ignore = "requires Z3"]
fn verified_swaps_reuse_the_stack_and_require_a_smaller_measure() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let reviewed = include_str!("../examples/tail.gilt");
    let source = dir.join("swap.gilt");
    let out = dir.join("app");
    fs::write(&source, reviewed).unwrap();
    let gilt = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_gilt"));
        command.current_dir(dir);
        command
    };
    assert!(
        gilt()
            .args(["baseline", "swap.gilt", "--out", "reviewed.json"])
            .status()
            .unwrap()
            .success()
    );
    let build = |text: &str| {
        fs::write(&source, text).unwrap();
        gilt()
            .args(["build", "swap.gilt", "--baseline", "reviewed.json"])
            .args(["--backend", "direct", "--out", "app"])
            .output()
            .unwrap()
    };
    let failed = build(&reviewed.replace("n - 1", "n"));
    assert!(!failed.status.success());
    assert!(!out.exists());
    let report: serde_json::Value = serde_json::from_slice(&failed.stdout).unwrap();
    assert_eq!(report["diagnostics"][0]["code"], "decreases", "{report}");
    let built = build(reviewed);
    assert!(built.status.success(), "{built:?}");
    let report: serde_json::Value = serde_json::from_slice(&built.stdout).unwrap();
    assert_eq!(report["artifacts"][0]["backend"], "direct");
    assert_eq!(report["source_proof"]["status"], "passed");
    let input = dir.join("input");
    fs::write(
        &input,
        "0 1000000 18446744073709551615 17\n0 1000001 18446744073709551615 17\n",
    )
    .unwrap();
    let run = Command::new("sh")
        .current_dir(dir)
        .args(["-c", "ulimit -s 256 && exec app/program"])
        .stdin(fs::File::open(input).unwrap())
        .output()
        .unwrap();
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"18446744073709551615\n17\n");
}
