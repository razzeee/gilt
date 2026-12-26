use std::{fs, process::Command};

#[test]
#[ignore = "requires Z3, Clang and ld64.lld"]
fn macos_dylib_and_header_match_the_build_report() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap()
    };
    fs::write(
        dir.join("flag.gilt"),
        "fn flag(x: bool) -> bool requires x; ensures result; { x }",
    )
    .unwrap();
    assert!(
        run(&["baseline", "flag.gilt", "--out", "flag.json"])
            .status
            .success()
    );
    let result = run(&[
        "build",
        "flag.gilt",
        "--baseline",
        "flag.json",
        "--target",
        "macos-arm64",
        "--emit",
        "sharedlib",
        "--backend",
        "llvm",
        "--out",
        "mac",
    ]);
    assert!(result.status.success(), "{result:?}");
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["source_proof"]["status"], "passed");
    let artifacts = report["artifacts"].as_array().unwrap();
    assert_eq!(artifacts.len(), 2);
    for path in ["libprogram.dylib", "program.h"] {
        let artifact = artifacts.iter().find(|a| a["path"] == path).unwrap();
        let bytes = fs::read(dir.join("mac").join(path)).unwrap();
        assert_eq!(artifact["sha256"], gilt::baseline::hash(bytes));
        assert_eq!(artifact["target"], "macos-arm64");
        assert_eq!(artifact["backend"], "llvm");
        assert_eq!(artifact["abi"], "aarch64-apple-darwin-gilt-v1");
        assert_eq!(artifact["execution"], "not-run");
        assert_eq!(artifact["translation_validation"], "not-run");
    }
    let image = fs::read(dir.join("mac/libprogram.dylib")).unwrap();
    assert_eq!(&image[..8], b"\xcf\xfa\xed\xfe\x0c\0\0\x01");
    assert_eq!(&image[12..16], &6u32.to_le_bytes());
}

#[test]
fn macos_dylib_reports_prerequisites_and_rejects_other_backends() {
    let temp = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(temp.path())
            .env("PATH", temp.path())
            .args(args)
            .output()
            .unwrap()
    };
    let list = run(&["build", "--list-targets"]);
    assert!(list.status.success());
    assert!(
        String::from_utf8_lossy(&list.stdout)
            .contains("macos-arm64 sharedlib llvm missing clang ld64.lld")
    );
    for (backend, expected) in [
        ("direct", "unsupported target"),
        ("c", "unsupported target"),
        ("llvm", "missing clang"),
        #[cfg(unix)]
        ("llvm", "missing ld64.lld"),
    ] {
        #[cfg(unix)]
        if expected == "missing ld64.lld" {
            std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_gilt"), temp.path().join("clang"))
                .unwrap();
        }
        let output = run(&[
            "build",
            "flag.gilt",
            "--baseline",
            "flag.json",
            "--target",
            "macos-arm64",
            "--emit",
            "sharedlib",
            "--backend",
            backend,
            "--out",
            "mac",
        ]);
        assert!(!output.status.success());
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(
            error.contains("macos-arm64") && error.contains(expected),
            "{error}"
        );
        assert!(!temp.path().join("mac").exists());
    }
}
