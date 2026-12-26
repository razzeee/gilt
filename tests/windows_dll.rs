use std::{fs, process::Command};

#[test]
fn windows_dll_reports_missing_tools_and_rejects_other_backends() {
    let temp = tempfile::tempdir().unwrap();
    let gilt = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_gilt"));
        command.env("PATH", temp.path()).current_dir(temp.path());
        command
    };
    let list = gilt().args(["build", "--list-targets"]).output().unwrap();
    assert!(list.status.success());
    assert!(
        String::from_utf8_lossy(&list.stdout)
            .contains("windows-x86_64 sharedlib llvm missing clang lld-link")
    );
    for (backend, expected) in [
        ("llvm", "missing clang"),
        ("direct", "unsupported target"),
        ("c", "unsupported target"),
    ] {
        let result = gilt()
            .args([
                "build",
                "flag.gilt",
                "--baseline",
                "flag.json",
                "--target",
                "windows-x86_64",
                "--emit",
                "sharedlib",
                "--backend",
                backend,
                "--out",
                "win",
            ])
            .output()
            .unwrap();
        let message = String::from_utf8_lossy(&result.stderr);
        assert!(!result.status.success());
        assert!(
            message.contains("windows-x86_64") && message.contains(expected),
            "{message}"
        );
        assert!(!temp.path().join("win").exists());
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_gilt"), temp.path().join("clang")).unwrap();
        let result = gilt()
            .args([
                "build",
                "flag.gilt",
                "--baseline",
                "flag.json",
                "--target",
                "all",
                "--emit",
                "sharedlib",
                "--out",
                "libs",
            ])
            .output()
            .unwrap();
        assert!(!result.status.success());
        let message = String::from_utf8_lossy(&result.stderr);
        assert!(
            message.contains("windows-x86_64 sharedlib llvm: missing lld-link"),
            "{message}"
        );
        assert!(!temp.path().join("libs").exists());
    }
}

#[test]
#[ignore = "requires Z3, Clang, lld-link and binutils"]
fn windows_dll_exports_the_checked_c_entry_point() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let run = |cmd: &str, args: &[&str]| {
        Command::new(cmd)
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap()
    };
    let gilt = env!("CARGO_BIN_EXE_gilt");
    let source = "fn flag(x: bool) -> bool requires x; ensures result; { x }";
    fs::write(dir.join("flag.gilt"), source).unwrap();
    assert!(
        run(gilt, &["baseline", "flag.gilt", "--out", "flag.json"])
            .status
            .success()
    );
    let build = || {
        run(
            gilt,
            &[
                "build",
                "flag.gilt",
                "--baseline",
                "flag.json",
                "--target",
                "windows-x86_64",
                "--emit",
                "sharedlib",
                "--out",
                "win",
            ],
        )
    };
    let result = build();
    assert!(result.status.success(), "{result:?}");
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["source_proof"]["status"], "passed");
    let artifacts = report["artifacts"].as_array().unwrap();
    assert_eq!(artifacts.len(), 3);
    for path in ["program.dll", "program.lib", "program.h"] {
        let artifact = artifacts.iter().find(|a| a["path"] == path).unwrap();
        let bytes = fs::read(dir.join("win").join(path)).unwrap();
        assert_eq!(artifact["sha256"], gilt::baseline::hash(bytes));
        assert_eq!(artifact["target"], "windows-x86_64");
        assert_eq!(artifact["backend"], "llvm");
        assert_eq!(artifact["abi"], "x86_64-windows-gilt-v1");
        assert_eq!(artifact["execution"], "not-run");
        assert_eq!(artifact["translation_validation"], "not-run");
    }
    let exports = run("objdump", &["-p", "win/program.dll"]);
    let headers = String::from_utf8(exports.stdout).unwrap();
    assert!(
        headers.contains("pei-x86-64") && headers.contains("gilt_v1_flag"),
        "{headers}"
    );
    assert!(headers.contains("gilt_abi_version"));
    fs::write(dir.join("client.c"), include_str!("windows_dll/client.c")).unwrap();
    let compile = run(
        "clang",
        &[
            "--target=x86_64-pc-windows-msvc",
            "-ffreestanding",
            "-Iwin",
            "-c",
            "client.c",
            "-o",
            "client.obj",
        ],
    );
    assert!(compile.status.success(), "{compile:?}");
    let link = run(
        "lld-link",
        &[
            "/entry:main",
            "/subsystem:console",
            "/nodefaultlib",
            "client.obj",
            "win/program.lib",
        ],
    );
    assert!(link.status.success(), "{link:?}");
    let imports = run("objdump", &["-p", "client.exe"]);
    let names = String::from_utf8(imports.stdout).unwrap();
    for name in ["program.dll", "gilt_abi_version", "gilt_v1_flag"] {
        assert!(names.contains(name), "{names}");
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        let all = run(
            gilt,
            &[
                "build",
                "flag.gilt",
                "--baseline",
                "flag.json",
                "--target",
                "all",
                "--emit",
                "sharedlib",
                "--out",
                "libs",
            ],
        );
        assert!(all.status.success(), "{all:?}");
        let report: serde_json::Value = serde_json::from_slice(&all.stdout).unwrap();
        assert_eq!(
            report["targets"],
            serde_json::json!(["native", "linux-arm64", "macos-arm64", "windows-x86_64"])
        );
        let artifacts = report["artifacts"].as_array().unwrap();
        assert_eq!(artifacts.len(), 9);
        for path in [
            "libprogram.so",
            "program.h",
            "linux-arm64/libprogram.so",
            "linux-arm64/program.h",
            "macos-arm64/libprogram.dylib",
            "macos-arm64/program.h",
            "windows-x86_64/program.dll",
            "windows-x86_64/program.lib",
            "windows-x86_64/program.h",
        ] {
            let artifact = artifacts.iter().find(|a| a["path"] == path).unwrap();
            let (target, backend) = if path.starts_with("windows-x86_64/") {
                ("windows-x86_64", "llvm")
            } else if path.starts_with("macos-arm64/") {
                ("macos-arm64", "llvm")
            } else if path.starts_with("linux-arm64/") {
                ("linux-arm64", "direct")
            } else {
                ("native", "direct")
            };
            assert_eq!(artifact["target"], target);
            assert_eq!(artifact["backend"], backend);
            let bytes = fs::read(dir.join("libs").join(path)).unwrap();
            assert_eq!(artifact["sha256"], gilt::baseline::hash(bytes));
        }
    }
    fs::rename(dir.join("win"), dir.join("valid")).unwrap();
    fs::write(dir.join("flag.gilt"), source.replace("{ x }", "{ false }")).unwrap();
    let rejected = build();
    assert!(!rejected.status.success());
    assert!(!dir.join("win").exists());
}
