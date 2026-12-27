#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::{fs, process::Command};

#[test]
fn late_branches_and_arrays_use_full_instruction_offsets() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let text = "a".repeat(33000);
    fs::write(
        dir.join("late.gilt"),
        format!(
            r#"program {{
                if arg(1) {{ write("{text}"); write("{text}"); }}
                let a[1]; a[0]=arg(1);
                if a[0] {{ print(73); }} else {{ print(42); }}
            }}"#
        ),
    )
    .unwrap();
    let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir)
        .args([
            "runtime",
            "late.gilt",
            "--backend",
            "direct",
            "--out",
            "app",
        ])
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    for (arg, expected) in [("0", "42\n".to_owned()), ("1", format!("{text}{text}73\n"))] {
        let run = Command::new(dir.join("app/program"))
            .arg(arg)
            .output()
            .unwrap();
        assert!(run.status.success());
        assert_eq!(run.stdout, expected.as_bytes());
    }
}

#[test]
fn direct_literal_must_fit_the_remaining_chunk() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    for len in [65319, 65320, 65321] {
        let text = "a".repeat(len);
        fs::write(
            dir.join("text.gilt"),
            format!(r#"program {{write("{text}");}}"#),
        )
        .unwrap();
        let out = dir.join(len.to_string());
        let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args(["runtime", "text.gilt", "--backend", "direct", "--out"])
            .arg(&out)
            .output()
            .unwrap();
        if len <= 65320 {
            assert!(build.status.success(), "{build:?}");
            let run = Command::new(out.join("program")).output().unwrap();
            assert!(run.status.success());
            assert_eq!(run.stdout, text.as_bytes());
        } else {
            assert_eq!(build.status.code(), Some(2));
            assert!(
                String::from_utf8_lossy(&build.stderr).contains("instruction storage exhausted")
            );
            assert!(!out.exists());
        }
    }
}

#[test]
fn scanner_reports_byte_spans_and_stops_at_the_first_error() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(
        dir.join("scan.gilt"),
        include_str!("../bootstrap/scan.gilt"),
    )
    .unwrap();
    let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir)
        .env("PATH", dir)
        .args([
            "runtime",
            "scan.gilt",
            "--backend",
            "direct",
            "--out",
            "app",
        ])
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    let app = dir.join("app/program");
    let elf = fs::read(&app).unwrap();
    assert_eq!(&elf[..4], b"\x7fELF");
    for i in 0..u16::from_le_bytes([elf[56], elf[57]]) as usize {
        let start = 64 + i * 56;
        assert_eq!(&elf[start..start + 4], &1u32.to_le_bytes());
    }
    for (name, input, web, runtime, events) in [
        ("empty", "", "0", "0", ""),
        (
            "a b",
            "a1\r\n\n// hi\n x<=23",
            "0",
            "0",
            "0 2 0 5 10 1 12 13 0 13 15 0 15 17 0",
        ),
        ("web", "1n\n42 + 3n", "1", "0", "0 2 0 3 5 2"),
        ("literal", "x\n\"oops\nnext", "0", "1", "0 1 0 2 7 3"),
        ("unicode", "\nλ\nabc", "0", "0", "1 3 4"),
    ] {
        fs::write(dir.join(name), input).unwrap();
        let run = Command::new(&app)
            .current_dir(dir)
            .args([name, web, runtime])
            .output()
            .unwrap();
        assert!(run.status.success(), "{run:?}");
        let expected: String = events
            .split_whitespace()
            .map(|n| format!("{n}\n"))
            .collect();
        assert_eq!(run.stdout, expected.as_bytes(), "{name}");
    }
    let verified = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir)
        .args([
            "runtime",
            "scan.gilt",
            "--backend",
            "direct",
            "--verify",
            "--out",
            "verified",
        ])
        .output()
        .unwrap();
    assert_eq!(verified.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&verified.stdout)
            .contains("file input is outside the verified numeric subset"),
        "{verified:?}"
    );
    assert!(!dir.join("verified").exists());
}

#[test]
fn selected_input_keeps_bytes_across_refills_and_checks_indices() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(
        dir.join("read.gilt"),
        r#"program {
        assert(arg_is(1, "read"));
        lines(2) {
            write("size=");
            print(length);
            if length { emit(byte(arg(3))); }
            print("!");
        }
    }"#,
    )
    .unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir)
        .args([
            "runtime",
            "read.gilt",
            "--backend",
            "direct",
            "--out",
            "app",
        ])
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    let mut bytes = vec![0; 65536];
    bytes.extend([255, 10, 10]);
    fs::write(dir.join("input"), bytes).unwrap();
    let run = |args: &[&str]| {
        Command::new(dir.join("app/program"))
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap()
    };
    let out = run(&["read", "input", "65536"]);
    assert!(out.status.success());
    assert_eq!(out.stdout, b"size=65537\n\xff!\nsize=0\n!\n");
    for args in [
        &["read"][..],
        &["read", "missing"],
        &["read", "."],
        &["rea", "input", "0"],
        &["reads", "input", "0"],
        &["read", "input", "65537"],
        &["read", "input", "4294967296"],
    ] {
        assert_eq!(run(args).status.code(), Some(2), "{args:?}");
    }
}

#[test]
fn fixed_arrays_reverse_the_filled_prefix() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(
        dir.join("reverse.gilt"),
        "program {
            let n = arg(1);
            let a[65536];
            let i = 0;
            while i < n {
                assert(a[i] == 0);
                a[i] = 4294967296 + i;
                i = i + 1;
            }
            i = 0;
            while i < n / 2 {
                let t[1];
                assert(t[0] == 0);
                t[0] = a[i];
                a[i] = a[n - 1 - i];
                a[n - 1 - i] = t[0];
                i = i + 1;
            }
            i = 0;
            while i < n {
                print(a[i]);
                i = i + 1;
            }
        }",
    )
    .unwrap();
    let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir)
        .env("PATH", dir)
        .args([
            "runtime",
            "reverse.gilt",
            "--backend",
            "direct",
            "--out",
            "app",
        ])
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    for n in [0, 1, 2, 5, 65535, 65536] {
        let run = Command::new(dir.join("app/program"))
            .arg(n.to_string())
            .output()
            .unwrap();
        assert!(run.status.success(), "{n}");
        let expected: String = (0..n)
            .rev()
            .map(|i| format!("{}\n", (1_u64 << 32) + i))
            .collect();
        assert_eq!(String::from_utf8(run.stdout).unwrap(), expected);
    }
}

#[test]
fn array_bounds_and_byte_ranges_use_the_full_value() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(
        dir.join("bytes.gilt"),
        "program {
            let a[1];
            bytes b[2];
            let i = arg(2);
            if arg(1) == 1 { print(a[i]); }
            if arg(1) == 2 { a[i] = 42; }
            if arg(1) == 3 { emit(i); }
            if arg(1) == 4 { b[1] = i; emit(b[0]); emit(b[1]); }
            if arg(1) == 5 { b[i] = 0; }
            if arg(1) == 6 { emit(b[i]); }
        }",
    )
    .unwrap();
    let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir)
        .args([
            "runtime",
            "bytes.gilt",
            "--backend",
            "direct",
            "--out",
            "app",
        ])
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    let run = |op: &str, value: u64| {
        Command::new(dir.join("app/program"))
            .arg(op)
            .arg(value.to_string())
            .output()
            .unwrap()
    };
    for byte in [0, 255] {
        let out = run("3", byte);
        assert!(out.status.success());
        assert_eq!(out.stdout, [byte as u8]);
    }
    let out = run("4", 255);
    assert!(out.status.success());
    assert_eq!(out.stdout, [0, 255]);
    for (op, limit) in [
        ("1", 1),
        ("2", 1),
        ("3", 256),
        ("4", 256),
        ("5", 2),
        ("6", 2),
    ] {
        for value in [limit, 1 << 32, u64::MAX] {
            let out = run(op, value);
            assert_eq!(out.status.code(), Some(2), "{op} {value}");
            assert!(out.stdout.is_empty());
        }
    }
}

#[test]
#[ignore = "requires Z3"]
fn verified_fill_preserves_the_unwritten_suffix() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let reviewed = include_str!("../examples/array_fill.gilt");
    fs::write(dir.join("reviewed.gilt"), reviewed).unwrap();
    let build = |source: &str, name: &str| {
        fs::write(dir.join("fill.gilt"), source).unwrap();
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args([
                "runtime",
                "fill.gilt",
                "--verify",
                "--baseline",
                "reviewed.gilt",
                "--backend",
                "direct",
                "--out",
                name,
            ])
            .output()
            .unwrap()
    };
    let result = build(reviewed, "good");
    assert!(result.status.success(), "{result:?}");
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["artifacts"][0]["backend"], "direct");
    assert!(report["source_proof"].is_object());
    let run = |args: &[&str]| {
        Command::new(dir.join("good/program"))
            .args(args)
            .output()
            .unwrap()
    };
    for (count, index, expected) in [
        ("0", "0", "0\n"),
        ("1", "0", "1\n"),
        ("255", "255", "0\n"),
        ("256", "255", "256\n"),
    ] {
        let out = run(&[count, index]);
        assert!(out.status.success());
        assert_eq!(out.stdout, expected.as_bytes());
    }
    assert_eq!(run(&["1"]).status.code(), Some(2));
    let failed = build(
        &reviewed.replace("values[i] = i + 1;", "values[i] = i;"),
        "bad",
    );
    assert!(!failed.status.success());
    assert!(!dir.join("bad").exists());
}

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
        write(\"i=\");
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
            ("0", "0", "i=00\n42\n"),
            ("017", "4294967296", "i=74294967296\n7\n"),
            ("9", "18446744073709551615", "i=918446744073709551615\n9\n"),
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
