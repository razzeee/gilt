#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::{fs, process::Command};

#[test]
fn ordinary_checks_trap_only_on_executed_paths() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(
        dir.join("checks.gilt"),
        "program {
            let x = arg(1);
            assert(x && (x == 1 || arg(2)));
            if x == 1 { print(wrapping_add(18446744073709551615, x)); }
            if x == 2 { print(arg(2) + 1); }
            if x == 3 { print(1 - arg(2)); }
            if x == 4 { print(x * arg(2)); }
            if x == 5 { print(x / (arg(2) - 1)); }
            if x == 6 { print(x % (arg(2) - 1)); }
        }",
    )
    .unwrap();
    let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir)
        .args([
            "runtime",
            "checks.gilt",
            "--backend",
            "direct",
            "--out",
            "app",
        ])
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    let run = |args: &[&str]| {
        Command::new(dir.join("app/program"))
            .args(args)
            .output()
            .unwrap()
    };
    assert_eq!(run(&["1"]).stdout, b"0\n");
    assert_eq!(run(&["2", "4294967296"]).stdout, b"4294967297\n");
    let max = "18446744073709551615";
    for args in [
        ["0", "1"],
        ["2", max],
        ["3", "2"],
        ["4", max],
        ["5", "1"],
        ["6", "1"],
    ] {
        let failed = run(&args);
        assert_eq!(failed.status.code(), Some(2), "{args:?}");
        assert!(failed.stdout.is_empty());
    }
}

#[test]
#[ignore = "requires Z3"]
fn numeric_loops_keep_runtime_checks_after_verification() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let source = dir.join("count.gilt");
    let baseline = dir.join("reviewed.gilt");
    let reviewed = "program {
        let n = arg(1) % 10;
        let i = 0;
        while i < n invariant i <= n; decreases n - i; {
            i = i + 1;
        }
        assert(i == n);
        write(i);
        print(arg(2));
        if arg(2) { print(i); } else { print(42); }
    }";
    fs::write(&baseline, reviewed).unwrap();
    let build = |text: &str, verified: bool, name: &str| {
        fs::write(&source, text).unwrap();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_gilt"));
        cmd.arg("runtime").arg(&source);
        if verified {
            cmd.args(["--verify", "--baseline"]).arg(&baseline);
        } else {
            cmd.env("PATH", dir);
        }
        cmd.args(["--backend", "direct", "--out"])
            .arg(dir.join(name))
            .output()
            .unwrap()
    };
    for (name, verified) in [("ordinary", false), ("verified", true)] {
        let result = build(reviewed, verified, name);
        assert!(result.status.success(), "{result:?}");
        let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(report["artifacts"][0]["backend"], "direct");
        assert_eq!(report["source_proof"].is_object(), verified);
        let run = |args: &[&str]| {
            Command::new(dir.join(name).join("program"))
                .args(args)
                .output()
                .unwrap()
        };
        for (x, y, expected) in [
            ("0", "0", "00\n42\n"),
            ("017", "4294967296", "74294967296\n7\n"),
            ("9", "18446744073709551615", "918446744073709551615\n9\n"),
        ] {
            let result = run(&[x, y]);
            assert!(result.status.success(), "{result:?}");
            assert_eq!(result.stdout, expected.as_bytes());
        }
        assert_eq!(run(&["1"]).status.code(), Some(2));
        for bad in ["", "-1", "+1", " 1", "2 ", "3x", "18446744073709551616"] {
            assert_eq!(run(&[bad, "0"]).status.code(), Some(2), "{bad}");
        }
    }
    let failed = build(&reviewed.replace("i <= n", "1"), true, "weakened");
    assert!(!failed.status.success());
    assert!(
        String::from_utf8_lossy(&failed.stdout).contains("error[contract-changed]"),
        "{failed:?}"
    );
    assert!(!dir.join("weakened").exists());
}
