#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::{fs, path::PathBuf, process::Command};

#[test]
#[ignore = "requires Z3"]
fn verified_byte_executable_runs_without_native_build_tools() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let source = dir.join("byte.gilt");
    let baseline = dir.join("contracts.json");
    let out = dir.join("app");
    let reviewed = "fn echo(value: u8) -> u8 ensures result == value; { value }";
    let trust = |contract| {
        let program = gilt::syntax::parse(contract).unwrap();
        fs::write(
            &baseline,
            serde_json::to_vec(&gilt::baseline::snapshot(&program)).unwrap(),
        )
        .unwrap();
    };
    trust(reviewed);
    let solver = gilt::symbolic::solver_path();
    let z3 = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|p| p.join(&solver))
        .find(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from(solver));
    let build = |text: &str| {
        fs::write(&source, text).unwrap();
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .env("PATH", dir)
            .env("GILT_Z3", &z3)
            .arg("build")
            .arg(&source)
            .arg("--baseline")
            .arg(&baseline)
            .args(["--backend", "direct", "--out"])
            .arg(&out)
            .output()
            .unwrap()
    };
    let failed = build(&reviewed.replace("{ value }", "{ 17 }"));
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stdout).contains("postcondition"));
    assert!(!out.exists());
    let built = build(reviewed);
    assert!(built.status.success(), "{built:?}");
    let report: serde_json::Value = serde_json::from_slice(&built.stdout).unwrap();
    assert_eq!(report["artifacts"][0]["backend"], "direct");
    assert_eq!(report["source_proof"]["status"], "passed");
    let run = |input: &str| {
        let path = dir.join("input");
        fs::write(&path, input).unwrap();
        Command::new(out.join("program"))
            .stdin(fs::File::open(path).unwrap())
            .output()
            .unwrap()
    };
    let input = (0..=255).map(|x| format!("0 {x}\n")).collect::<String>();
    let all = run(&input);
    assert!(all.status.success(), "{all:?}");
    assert_eq!(
        String::from_utf8(all.stdout).unwrap(),
        (0..=255).map(|x| format!("{x}\n")).collect::<String>()
    );
    assert_eq!(run("0\t+000\r\n0 255").stdout, b"0\n255\n");
    for bad in [
        "0 256",
        "0 18446744073709551616",
        "0 -1",
        "0 1x",
        "1 0",
        "0",
        "+",
        "x",
    ] {
        assert_eq!(run(bad).status.code(), Some(4), "{bad}");
    }
    fs::rename(&out, dir.join("echo")).unwrap();
    let fixed = "fn fixed(x: u8) -> u8 ensures result == 213; { 213 }";
    trust(fixed);
    let built = build(fixed);
    assert!(built.status.success(), "{built:?}");
    assert_eq!(run("0 0 0 255").stdout, b"213\n213\n");
    assert_eq!(run("0 256").status.code(), Some(4));
}
