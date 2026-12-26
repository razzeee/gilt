use std::{fs, process::Command};

#[test]
#[ignore = "requires Z3 and objdump"]
fn cross_build_reports_an_unexecuted_windows_console_image() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let source = dir.join("echo.gilt");
    let baseline = dir.join("contracts.json");
    let out = dir.join("app");
    let reviewed = "fn echo(x: u64) -> u64 ensures result == x; { x }";
    fs::write(&source, reviewed).unwrap();
    let gilt = || Command::new(env!("CARGO_BIN_EXE_gilt"));
    assert!(
        gilt()
            .arg("baseline")
            .arg(&source)
            .arg("--out")
            .arg(&baseline)
            .status()
            .unwrap()
            .success()
    );
    let build = || {
        gilt()
            .arg("build")
            .arg(&source)
            .arg("--baseline")
            .arg(&baseline)
            .args(["--target", "windows-x86_64", "--backend", "direct", "--out"])
            .arg(&out)
            .output()
            .unwrap()
    };
    let result = build();
    assert!(result.status.success(), "{result:?}");
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    let artifact = &report["artifacts"][0];
    assert_eq!(artifact["target"], "windows-x86_64");
    assert_eq!(artifact["backend"], "direct");
    assert_eq!(artifact["execution"], "not-run");
    assert_eq!(artifact["translation_validation"], "not-run");
    assert_eq!(artifact["path"], "program.exe");
    let inspect = Command::new("objdump")
        .arg("-p")
        .arg(out.join("program.exe"))
        .output()
        .unwrap();
    assert!(inspect.status.success(), "{inspect:?}");
    let headers = String::from_utf8(inspect.stdout).unwrap();
    assert!(
        headers.contains("pei-x86-64") && headers.contains("Windows CUI"),
        "{headers}"
    );
    fs::rename(&out, dir.join("valid")).unwrap();
    fs::write(&source, reviewed.replace("{ x }", "{ x + 0 }")).unwrap();
    let unsupported = build();
    assert!(!unsupported.status.success());
    assert!(String::from_utf8_lossy(&unsupported.stderr).contains("windows-x86_64"));
    assert!(!out.exists());
}
