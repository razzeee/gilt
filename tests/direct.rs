#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf, process::Command};

#[test]
#[ignore = "requires Z3"]
fn verified_integer_executables_run_without_native_build_tools() {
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
            .env("PATH", dir)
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

    fs::rename(&out, dir.join("fixed")).unwrap();
    let split = "fn split(x: u8) -> u8 ensures result <= 30; { x / 16 + x % 16 }";
    trust(split);
    let reject = |text: &str| {
        let failed = build(text);
        assert_eq!(failed.status.code(), Some(1), "{failed:?}");
        let report: serde_json::Value = serde_json::from_slice(&failed.stdout).unwrap();
        assert_eq!(report["diagnostics"][0]["code"], "arithmetic", "{report}");
        assert!(!out.exists());
    };
    for bad in ["(x + 1) / 16", "x / x", "x % x"] {
        reject(&split.replace("x / 16 + x % 16", bad));
    }
    let built = build(split);
    assert!(built.status.success(), "{built:?}");
    let all = run(&input);
    assert!(all.status.success(), "{all:?}");
    let expected: String = (0..256)
        .map(|x| format!("{}\n", (x >> 4) + (x & 15)))
        .collect();
    assert_eq!(all.stdout, expected.as_bytes());

    fs::rename(&out, dir.join("split")).unwrap();
    let wide = "fn wide(x: u64) -> u64 ensures result == x; { (x / 10) * 10 + x % 10 }";
    trust(wide);
    for bad in ["(x + 1) - 1", "(x * 2) / 2", "x / (x / x)", "x % x + x"] {
        reject(&wide.replace("(x / 10) * 10 + x % 10", bad));
    }
    let built = build(wide);
    assert!(built.status.success(), "{built:?}");
    let result = run("0 0\n0 4294967296\n0 +18446744073709551615");
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"0\n4294967296\n18446744073709551615\n");
    for bad in [
        "0 18446744073709551616",
        "0 20000000000000000000",
        "4294967296 1",
    ] {
        assert_eq!(run(bad).status.code(), Some(4), "{bad}");
    }

    fs::rename(&out, dir.join("wide")).unwrap();
    let policy = "fn widen(x: i8) -> i64 ensures result == x; { convert<i64>(x) }
        fn choose(x: i8, y: u32) -> i64
        ensures result == (if x < 0 { x } else { y });
        { if x < 0 { widen(x) } else { convert<i64>(y) } }
        fn echo(x: i64) -> i64 ensures result == x; { x }";
    trust(policy);
    let failed = build(&policy.replace("if x < 0 { widen(x) }", "if x > 0 { widen(x) }"));
    assert_eq!(failed.status.code(), Some(1), "{failed:?}");
    assert!(String::from_utf8_lossy(&failed.stdout).contains("postcondition"));
    assert!(!out.exists());
    let built = build(policy);
    assert!(built.status.success(), "{built:?}");
    let values = run("1 -128 0\n1 +127 4294967295\n2 -9223372036854775808\n2 9223372036854775807");
    assert!(values.status.success(), "{values:?}");
    assert_eq!(
        values.stdout,
        b"-128\n4294967295\n-9223372036854775808\n9223372036854775807\n"
    );
    for bad in [
        "0 -129",
        "0 128",
        "1 0 -0",
        "1 0 4294967296",
        "1 0",
        "2 -",
        "2 +",
        "2 -1x",
        "2 9223372036854775808",
        "2 -9223372036854775809",
        "2 18446744073709551616",
    ] {
        let output = run(&format!("0 -9\n{bad}"));
        assert_eq!(output.status.code(), Some(4), "{bad}: {output:?}");
        assert_eq!(output.stdout, b"-9\n", "{bad}");
    }
}

#[test]
fn direct_arithmetic_traps_at_the_first_unsafe_operation() {
    let temp = tempfile::tempdir().unwrap();
    let binary = temp.path().join("program");
    let input = temp.path().join("input");
    for (ty, max) in [("u8", 255), ("u64", u64::MAX)] {
        for (body, safe, expected, unsafe_input) in [
            ("(x + 1) - 1", max - 1, max - 1, max),
            ("x - 1", max, max - 1, 0),
            ("x * 2", max / 2, max - 1, max / 2 + 1),
            ("x * x", 15, 225, max),
            ("x / x", max, 1, 0),
            (&format!("{max} / x"), 1, max, 0),
            ("x % x", max, 0, 0),
            ("(x / 10) - 1", max, max / 10 - 1, 0),
            ("(x % 10) - 1", max, 4, 0),
        ] {
            let source = format!("fn f(x: {ty}) -> {ty} ensures result == x; {{ {body} }}");
            let mut program = gilt::syntax::parse(&source).unwrap();
            gilt::engine::validate(&mut program).unwrap();
            fs::write(&binary, gilt::runtime::direct(&program).unwrap()).unwrap();
            fs::set_permissions(&binary, fs::Permissions::from_mode(0o700)).unwrap();
            fs::write(&input, format!("0 {safe}\n0 {unsafe_input}\n")).unwrap();
            let run = Command::new(&binary)
                .stdin(fs::File::open(&input).unwrap())
                .output()
                .unwrap();
            assert_eq!(run.status.code(), Some(3), "{source}: {run:?}");
            assert_eq!(run.stdout, format!("{expected}\n").as_bytes(), "{source}");
        }
    }
}
