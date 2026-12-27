#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

#[path = "fixtures/translation.rs"]
mod fixtures;
use fixtures::{gilt, reviewed};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fs, process::Command};

fn execute_pair(path: &std::path::Path, x: u64, d: u64) -> (i32, String) {
    let record = path.with_file_name("record");
    fs::write(&record, format!("0 {x} {d}\n")).unwrap();
    let out = Command::new(path)
        .stdin(fs::File::open(record).unwrap())
        .output()
        .unwrap();
    (
        out.status.code().unwrap(),
        String::from_utf8(out.stdout).unwrap(),
    )
}

#[test]
#[ignore = "requires Z3"]
fn wide_preconditions_require_admission_and_distinguish_rejection_from_traps() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let source = "fn ratio(x: u64, d: u64) -> u64 requires d != 0; ensures true; { x / d }";
    fs::write(dir.join("ratio.gilt"), source).unwrap();
    let run = |args: &[&str], ok| gilt(dir, args, ok);
    reviewed(&dir.join("contracts.json"), &["ratio"]);
    let mut build: Value = serde_json::from_slice(&run(
        &[
            "build",
            "ratio.gilt",
            "--baseline",
            "contracts.json",
            "--backend",
            "direct",
            "--require-translation-validation",
            "--out",
            "app",
        ],
        true,
    ))
    .unwrap();
    let artifact = &build["artifacts"][0];
    assert_eq!(artifact["translation_admission"], "sat");
    assert_eq!(artifact["translation_validation"], "passed");
    assert_eq!(
        artifact["inputs_checked"],
        "340282366920938463463374607431768211456"
    );
    let path = dir.join("app/program");
    assert_eq!(execute_pair(&path, 9, 0), (4, String::new()));
    assert_eq!(execute_pair(&path, 9, 2), (0, "4\n".into()));
    let mut elf = fs::read(&path).unwrap();
    let check = || {
        serde_json::from_slice::<Value>(&run(
            &["validate-translation", "ratio.gilt", "app/program"],
            false,
        ))
        .unwrap()
    };
    let at = elf
        .windows(5)
        .position(|w| w == [0x58, 0x85, 0xc0, 0x0f, 0x84])
        .unwrap();
    let rel = i32::from_le_bytes(elf[at + 5..at + 9].try_into().unwrap());
    elf[at + 5..at + 9].copy_from_slice(&(rel + 10).to_le_bytes());
    fs::write(&path, &elf).unwrap();
    let digest = format!("{:x}", Sha256::digest(&elf));
    build["artifacts"][0]["sha256"] = digest.clone().into();
    fs::write(
        dir.join("app/build.json"),
        serde_json::to_vec(&build).unwrap(),
    )
    .unwrap();
    let report = check();
    assert_eq!(report["sha256"], digest);
    assert_eq!(report["translation_validation"], "failed", "{report}");
    assert_eq!(report["expected_exit"], 4);
    assert_eq!(report["exit"], 3);
    assert_eq!(report["input"][1], 0);
    assert_eq!(
        execute_pair(&path, report["input"][0].as_u64().unwrap(), 0),
        (3, String::new())
    );
    assert_eq!(report["expression"]["start"], source.find("d !=").unwrap());
    assert_eq!(report["source_proof"], "not-run");
    assert_eq!(report["execution"], "not-run");
    assert_eq!(report["certificate_replay"], "not-run");
    let impossible = source.replace("d != 0", "d != d");
    fs::write(dir.join("ratio.gilt"), &impossible).unwrap();
    let mut program = gilt::syntax::parse(&impossible).unwrap();
    gilt::engine::validate(&mut program).unwrap();
    fs::write(&path, gilt::runtime::direct(&program).unwrap()).unwrap();
    let report = check();
    assert_eq!(report["translation_admission"], "unsat");
    assert_eq!(report["translation_validation"], "failed");
}

#[test]
#[ignore = "requires Z3"]
fn guarded_division_checks_argument_order_and_short_circuiting() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = dir.join("program");
    let emit = |source: &str| {
        fs::write(dir.join("ratio.gilt"), source).unwrap();
        let mut program = gilt::syntax::parse(source).unwrap();
        gilt::engine::validate(&mut program).unwrap();
        let elf = gilt::runtime::direct(&program).unwrap();
        fs::write(&path, &elf).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        elf
    };
    let check = |ok| {
        let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args(["validate-translation", "ratio.gilt", "program"])
            .output()
            .unwrap();
        assert_eq!(output.status.success(), ok, "{output:?}");
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let source = "fn ratio(x: u64, d: u64) -> u64 ensures true; { if d != 0 && 10 / d > 1 { x } else { d } }";
    let elf = emit(source);
    assert_eq!(check(true)["translation_validation"], "passed");
    assert_eq!(execute_pair(&path, 9, 0), (0, "0\n".into()));
    assert_eq!(
        execute_pair(&path, u64::MAX, 2),
        (0, "18446744073709551615\n".into())
    );
    for swap in [true, false] {
        let mut changed = elf.clone();
        if swap {
            for i in 0..changed.len() - 6 {
                if changed[i..i + 2] == [0xff, 0xb6] {
                    changed[i + 2] ^= 8;
                }
            }
        } else {
            let branch = changed
                .windows(5)
                .position(|w| w == [0x58, 0x85, 0xc0, 0x0f, 0x84])
                .unwrap();
            changed[branch + 4] = 0x85;
        }
        fs::write(&path, &changed).unwrap();
        let report = check(false);
        assert_eq!(report["translation_validation"], "failed", "{report}");
        assert_eq!(report["sha256"], format!("{:x}", Sha256::digest(&changed)));
        let x = report["input"][0].as_u64().unwrap();
        let d = report["input"][1].as_u64().unwrap();
        let expected = if (1..=5).contains(&d) { x } else { d };
        assert_eq!(report["expected"], expected);
        let (exit, stdout) = execute_pair(&path, x, d);
        assert_eq!(report["exit"], exit);
        assert_eq!(report["actual"], stdout);
        assert_ne!((exit, stdout), (0, format!("{expected}\n")));
    }
    emit("fn ratio(x: u64, d: u64) -> bool ensures true; { x == 0 || 10 / d <= x }");
    assert_eq!(check(true)["translation_validation"], "passed");
    assert_eq!(execute_pair(&path, 0, 0), (0, "1\n".into()));
    assert_eq!(execute_pair(&path, 1, 0), (3, String::new()));
    let mut guarded = emit(
        "fn inc(x: u64, d: u64) -> u64 ensures true; { if x < 18446744073709551615 { x + 1 } else { d } }",
    );
    assert_eq!(check(true)["translation_validation"], "passed");
    assert_eq!(execute_pair(&path, u64::MAX, 7), (0, "7\n".into()));
    let compare = guarded
        .windows(5)
        .position(|w| w == [0x48, 0x39, 0xc8, 0x0f, 0x92])
        .unwrap();
    guarded[compare + 4] = 0x96;
    fs::write(&path, &guarded).unwrap();
    let overflow = check(false);
    assert_eq!(overflow["translation_validation"], "failed", "{overflow}");
    assert_eq!(overflow["input"][0], u64::MAX);
    assert_eq!(overflow["expected"], overflow["input"][1]);
    assert_eq!(overflow["exit"], 3);
    assert_eq!(
        execute_pair(&path, u64::MAX, overflow["input"][1].as_u64().unwrap()),
        (3, String::new())
    );
    let jump = guarded
        .windows(5)
        .position(|w| w == [0x58, 0x85, 0xc0, 0x0f, 0x84])
        .unwrap();
    guarded[jump + 5..jump + 9].copy_from_slice(&(-9i32).to_le_bytes());
    fs::write(&path, guarded).unwrap();
    assert_eq!(check(false)["translation_validation"], "unsupported");
}

#[test]
#[ignore = "requires Z3"]
fn wide_translation_checks_the_full_domain_and_replays_changed_arithmetic() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let source = "fn half(x: u64) -> u64 ensures result > 0; { x / 2 + 1 }";
    fs::write(dir.join("half.gilt"), source).unwrap();
    let run = |args: &[&str], ok| gilt(dir, args, ok);
    reviewed(&dir.join("contracts.json"), &["half"]);
    let mut build: Value = serde_json::from_slice(&run(
        &[
            "build",
            "half.gilt",
            "--baseline",
            "contracts.json",
            "--backend",
            "direct",
            "--require-translation-validation",
            "--out",
            "app",
        ],
        true,
    ))
    .unwrap();
    let artifact = &build["artifacts"][0];
    assert_eq!(artifact["translation_validation"], "passed");
    assert_eq!(artifact["translation_solver"], "z3");
    assert_eq!(
        artifact["translation_solver_path"],
        gilt::symbolic::solver_path()
    );
    assert_eq!(
        artifact["translation_solver_args"],
        serde_json::json!(["-in", "-smt2"])
    );
    assert_eq!(artifact["certificate_replay"], "not-run");
    assert_eq!(artifact["inputs_checked"], "18446744073709551616");
    let timed_out: Value = serde_json::from_slice(&run(
        &[
            "build",
            "half.gilt",
            "--baseline",
            "contracts.json",
            "--backend",
            "direct",
            "--require-translation-validation",
            "--translation-timeout-ms",
            "0",
            "--out",
            "expired",
        ],
        false,
    ))
    .unwrap();
    assert_eq!(
        timed_out["artifacts"][0]["translation_validation"],
        "timed-out"
    );
    assert!(!dir.join("expired").exists());
    let path = dir.join("app/program");
    let mut elf = fs::read(&path).unwrap();
    let at = elf
        .windows(3)
        .position(|w| w == [0x48, 0x01, 0xc8])
        .unwrap();
    elf[at + 1] = 0x29;
    fs::write(&path, &elf).unwrap();
    let digest = format!("{:x}", Sha256::digest(&elf));
    build["artifacts"][0]["sha256"] = digest.clone().into();
    fs::write(
        dir.join("app/build.json"),
        serde_json::to_vec(&build).unwrap(),
    )
    .unwrap();
    let report: Value = serde_json::from_slice(&run(
        &["validate-translation", "half.gilt", "app/program"],
        false,
    ))
    .unwrap();
    assert_eq!(report["sha256"], digest);
    assert_eq!(report["source_sha256"], build["source_sha256"]);
    assert_ne!(
        report["translation_query_sha256"],
        build["artifacts"][0]["translation_query_sha256"]
    );
    assert_eq!(report["translation_validation"], "failed");
    assert_eq!(report["function"], "half");
    assert_eq!(report["expression"]["start"], source.find("x / 2").unwrap());
    assert_eq!(report["expression"]["end"], source.find(" }").unwrap());
    let x = report["input"].as_u64().unwrap();
    assert_eq!(report["expected"], x / 2 + 1);
    let record = dir.join("record");
    fs::write(&record, format!("0 {x}\n")).unwrap();
    let actual = Command::new(&path)
        .stdin(fs::File::open(record).unwrap())
        .output()
        .unwrap();
    let changed = (x / 2).checked_sub(1);
    assert_eq!(
        actual.status.code(),
        Some(if changed.is_some() { 0 } else { 3 })
    );
    assert_eq!(report["exit"], actual.status.code().unwrap());
    assert_eq!(
        actual.stdout,
        changed
            .map_or_else(String::new, |n| format!("{n}\n"))
            .as_bytes()
    );
    assert_eq!(report["actual"], String::from_utf8(actual.stdout).unwrap());
    elf[at + 1] = 0x31;
    fs::write(&path, &elf).unwrap();
    let unsupported: Value = serde_json::from_slice(&run(
        &["validate-translation", "half.gilt", "app/program"],
        false,
    ))
    .unwrap();
    assert_eq!(unsupported["translation_validation"], "unsupported");
}

#[test]
#[ignore = "requires Z3"]
fn wide_traps_include_zero_divisors_and_the_last_input() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = dir.join("program");
    let check = |success| {
        let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args(["validate-translation", "test.gilt", "program"])
            .output()
            .unwrap();
        assert_eq!(output.status.success(), success, "{output:?}");
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    for (body, x, result) in [
        ("x * x", 1u64 << 32, None),
        ("x * x", (1u64 << 32) - 1, Some(18446744065119617025u64)),
        ("10 % x", 0, None),
        ("10 % x", 3, Some(1)),
        ("10 / x", 0, None),
        ("x - 1", 0, None),
        ("x", u64::MAX, Some(u64::MAX)),
        ("(x + 1) - 1", u64::MAX, None),
    ] {
        let text = format!("fn test_value(x: u64) -> u64 ensures true; {{ {body} }}");
        fs::write(dir.join("test.gilt"), &text).unwrap();
        let mut program = gilt::syntax::parse(&text).unwrap();
        gilt::engine::validate(&mut program).unwrap();
        let mut elf = gilt::runtime::direct(&program).unwrap();
        fs::write(&path, &elf).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(check(true)["translation_validation"], "passed");
        let run = |input| {
            let record = dir.join("record");
            fs::write(&record, format!("0 {input}\n")).unwrap();
            Command::new(&path)
                .stdin(fs::File::open(record).unwrap())
                .output()
                .unwrap()
        };
        let actual = run(x);
        assert_eq!(
            actual.status.code(),
            Some(if result.is_some() { 0 } else { 3 })
        );
        assert_eq!(
            actual.stdout,
            result
                .map_or_else(String::new, |n| format!("{n}\n"))
                .as_bytes()
        );
        if body == "(x + 1) - 1" {
            for i in 0..elf.len() - 3 {
                if elf[i..i + 3] == [0x48, 0xb8, 1] {
                    elf[i + 2] = 0;
                }
            }
            fs::write(&path, &elf).unwrap();
            let report = check(false);
            assert_eq!(report["translation_validation"], "failed");
            assert_eq!(report["input"], u64::MAX);
            assert_eq!(report["expected_exit"], 3);
            assert_eq!(report["expression"]["end"], text.find(" - 1").unwrap());
            let replay = run(report["input"].as_u64().unwrap());
            assert!(replay.status.success());
            assert_eq!(replay.stdout, b"18446744073709551615\n");
        }
    }
}

#[test]
#[ignore = "requires Z3"]
fn inherited_solver_pipes_cannot_extend_the_translation_deadline() {
    use std::{
        os::unix::fs::PermissionsExt,
        time::{Duration, Instant},
    };
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(
        dir.join("id.gilt"),
        "fn id(x: u64) -> u64 ensures result == x; { x }",
    )
    .unwrap();
    reviewed(&dir.join("trusted.json"), &["id"]);
    let wrapper = dir.join("solver");
    fs::write(
        &wrapper,
        r#"#!/bin/sh
if [ "$1" != -in ]; then exec "$REAL_Z3" "$@"; fi
cat > query
if grep -q 'echo "done"' query; then
    sleep 5 &
    exit 0
fi
exec "$REAL_Z3" "$@" < query
"#,
    )
    .unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
    let start = Instant::now();
    let out = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir)
        .env("REAL_Z3", gilt::symbolic::solver_path())
        .env("GILT_Z3", &wrapper)
        .args([
            "build",
            "id.gilt",
            "--baseline",
            "trusted.json",
            "--backend",
            "direct",
            "--require-translation-validation",
            "--translation-timeout-ms",
            "250",
            "--out",
            "app",
        ])
        .output()
        .unwrap();
    assert!(start.elapsed() < Duration::from_secs(4), "{out:?}");
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let artifact = &report["artifacts"][0];
    assert_eq!(artifact["translation_validation"], "incomplete", "{report}");
    assert_eq!(
        artifact["translation_solver_path"],
        wrapper.to_str().unwrap()
    );
    assert_eq!(
        artifact["translation_solver_executable"],
        wrapper.canonicalize().unwrap().to_str().unwrap()
    );
    assert!(!dir.join("app").exists());
}

#[test]
fn wide_translation_requires_a_complete_solver_response_and_known_runner() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let text = "fn identity(x: u64) -> u64 ensures true; { x }";
    fs::write(dir.join("test.gilt"), text).unwrap();
    let mut program = gilt::syntax::parse(text).unwrap();
    gilt::engine::validate(&mut program).unwrap();
    let mut elf = gilt::runtime::direct(&program).unwrap();
    fs::write(dir.join("program"), &elf).unwrap();
    let solver = dir.join("solver");
    let check = |status| {
        let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .env("GILT_Z3", &solver)
            .args(["validate-translation", "test.gilt", "program"])
            .output()
            .unwrap();
        assert!(!output.status.success(), "{output:?}");
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["translation_validation"], status);
        assert_eq!(report["inputs_checked"], 0);
        assert_eq!(report["translation_solver_path"], solver.to_str().unwrap());
    };
    check("incomplete");
    for reply in ["unknown", "unsat", "sat"] {
        fs::write(&solver, format!("#!/bin/sh\necho {reply}\n")).unwrap();
        fs::set_permissions(&solver, fs::Permissions::from_mode(0o755)).unwrap();
        check("incomplete");
    }
    let write = elf
        .windows(4)
        .position(|w| w == [0x80, 0xc2, 48, 0x48])
        .unwrap();
    elf[write + 2] = 49;
    fs::write(dir.join("program"), &elf).unwrap();
    check("unsupported");
}

#[test]
fn traps_and_short_circuiting_match_checked_byte_operations() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let binary = dir.join("program");
    let source = dir.join("policy.gilt");
    let validate = |success| -> Value {
        let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .arg("validate-translation")
            .arg(&source)
            .arg(&binary)
            .output()
            .unwrap();
        assert_eq!(output.status.success(), success, "{output:?}");
        serde_json::from_slice(&output.stdout).unwrap()
    };
    for (body, ty, traps) in [
        ("x + 1", "u8", 1),
        ("x - 3", "u8", 3),
        ("x * x", "u8", 240),
        ("255 / x", "u8", 1),
        ("255 % x", "u8", 1),
        ("if x == 255 { 1 } else { 255 / x }", "u8", 1),
        ("!(x == 0 || 255 / x < 1) && x % x == 0", "bool", 0),
        ("(x + 1) - 1", "u8", 1),
    ] {
        let text = format!("fn policy(x: u8) -> {ty} ensures true; {{ {body} }}");
        fs::write(&source, &text).unwrap();
        let mut program = gilt::syntax::parse(&text).unwrap();
        gilt::engine::validate(&mut program).unwrap();
        let mut elf = gilt::runtime::direct(&program).unwrap();
        fs::write(&binary, &elf).unwrap();
        let passed = validate(true);
        assert_eq!(passed["translation_checker"], "linux-x86-64-u8-v1");
        assert!(passed["translation_trust"].to_string().contains("decimal"));
        assert!(passed.get("translation_timeout_ms").is_some());
        assert_eq!(passed["certificate_replay"], "not-run");
        assert_eq!(passed["inputs_checked"], 256);
        assert_eq!(passed["arithmetic_traps"], traps, "{body}");
        if body == "if x == 255 { 1 } else { 255 / x }" {
            let at = elf
                .windows(5)
                .position(|w| w == [0x48, 0x85, 0xc9, 0x0f, 0x84])
                .unwrap();
            elf[at + 4] = 0x85;
            fs::write(&binary, &elf).unwrap();
            let report = validate(false);
            assert_eq!(report["translation_validation"], "failed");
            assert_eq!(report["reason"], "hardware divide fault");
            assert_eq!(report["function"], "policy");
            assert_eq!(report["input"], 0);
            let start = text.find("255 / x").unwrap();
            assert_eq!(report["expression"]["start"], start);
            assert_eq!(report["expression"]["end"], start + "255 / x".len());
            assert_eq!(report["expected"], "arithmetic trap");
            assert_eq!(report["expected_exit"], 3);
        }
        if body == "(x + 1) - 1" {
            let guard = elf
                .windows(8)
                .position(|w| w == [0x48, 0x3d, 255, 0, 0, 0, 0x0f, 0x87])
                .unwrap();
            elf[guard + 7] = 0x83;
            fs::write(&binary, &elf).unwrap();
            let report = validate(false);
            assert_eq!(report["translation_validation"], "failed");
            assert_eq!(report["input"], 254);
            assert_eq!(report["exit"], 3);
            assert_eq!(report["expected"], 254);
            assert_eq!(report["expression"]["end"], text.find(" - 1").unwrap());
            elf[guard + 7] = 0x87;
            elf[guard + 2..guard + 6].copy_from_slice(&256u32.to_le_bytes());
            fs::write(&binary, &elf).unwrap();
            let report = validate(false);
            assert_eq!(report["translation_validation"], "failed");
            assert_eq!(report["input"], 255);
            assert_eq!(report["expected"], "arithmetic trap");
            assert_eq!(report["expected_exit"], 3);
            assert_eq!(report["exit"], 0);
            assert_eq!(report["actual"], "255\n");
        }
    }
}

#[test]
#[ignore = "requires Z3"]
fn changed_condition_and_arithmetic_expose_the_first_wrong_byte() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let source = "fn next(x: u8) -> u8 ensures result > 0; { if x == 255 { 1 } else { x + 1 } }";
    fs::write(dir.join("next.gilt"), source).unwrap();
    let run = |args: &[&str], ok| gilt(dir, args, ok);
    reviewed(&dir.join("contracts.json"), &["next"]);
    let mut build: Value = serde_json::from_slice(&run(
        &[
            "build",
            "next.gilt",
            "--baseline",
            "contracts.json",
            "--backend",
            "direct",
            "--require-translation-validation",
            "--out",
            "app",
        ],
        true,
    ))
    .unwrap();
    let check = |success| -> Value {
        serde_json::from_slice(&run(
            &["validate-translation", "next.gilt", "app/program"],
            success,
        ))
        .unwrap()
    };
    assert_eq!(build["artifacts"][0]["translation_validation"], "passed");
    assert_eq!(build["artifacts"][0]["inputs_checked"], 256);
    assert_eq!(check(true)["inputs_checked"], 256);
    let path = dir.join("app/program");
    let original = fs::read(&path).unwrap();
    for (pattern, offset, replacement, input, expression, exit, stdout) in [
        (
            &[0x58, 0x85, 0xc0, 0x0f, 0x84][..],
            4,
            0x85,
            1,
            "x == 255",
            0,
            "1\n",
        ),
        (&[0x48, 0x01, 0xc8], 1, 0x29, 0, "x + 1", 3, ""),
    ] {
        let mut elf = original.clone();
        let pos = elf
            .windows(pattern.len())
            .position(|w| w == pattern)
            .unwrap();
        elf[pos + offset] = replacement;
        fs::write(&path, &elf).unwrap();
        let digest = format!("{:x}", Sha256::digest(&elf));
        build["artifacts"][0]["sha256"] = digest.clone().into();
        fs::write(
            dir.join("app/build.json"),
            serde_json::to_vec(&build).unwrap(),
        )
        .unwrap();
        let report = check(false);
        assert_eq!(report["sha256"], digest);
        assert_eq!(report["translation_validation"], "failed");
        assert_eq!(report["function"], "next");
        assert_eq!(report["input"], input);
        assert_eq!(report["expected"], input + 1);
        assert_eq!(
            report["expression"]["start"],
            source.find(expression).unwrap()
        );
        assert_eq!(
            report["expression"]["end"],
            source.find(expression).unwrap() + expression.len()
        );
        let record = dir.join("record");
        fs::write(&record, format!("0 {input}\n")).unwrap();
        let actual = Command::new(&path)
            .stdin(fs::File::open(record).unwrap())
            .output()
            .unwrap();
        assert_eq!(actual.status.code(), Some(exit));
        assert_eq!(actual.stdout, stdout.as_bytes());
        assert_eq!(report["exit"], exit);
        assert_eq!(report["actual"], stdout);
    }
}

#[test]
#[ignore = "requires Z3"]
fn required_validation_rejects_the_whole_build_unless_every_artifact_passes() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(
        dir.join("fixed.gilt"),
        "fn fixed(x: u8) -> u8 ensures result == 213; { 213 }",
    )
    .unwrap();
    let gcc = dir.join("gcc");
    fs::write(
        &gcc,
        "#!/bin/sh\nif [ \"$1\" = -dumpmachine ]; then echo x86_64-linux-gnu; exit; fi\nwhile [ $# -gt 1 ] && [ \"$1\" != -o ]; do shift; done\ncp candidate \"$2\"\n",
    )
    .unwrap();
    fs::set_permissions(gcc, fs::Permissions::from_mode(0o755)).unwrap();
    let run = |args: &[&str], success| {
        let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .env(
                "PATH",
                format!("{}:{}", dir.display(), std::env::var("PATH").unwrap()),
            )
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.success(), success, "{output:?}");
        output.stdout
    };
    reviewed(&dir.join("fixed.json"), &["fixed"]);
    let build = ["build", "fixed.gilt", "--baseline", "fixed.json", "--out"];
    let original: Value = serde_json::from_slice(&run(
        &[&build[..], &["original", "--backend", "direct"]].concat(),
        true,
    ))
    .unwrap();
    let elf = fs::read(dir.join("original/program")).unwrap();
    let manifest = fs::read(dir.join("original/build.json")).unwrap();
    let required = ["release", "--require-translation-validation"];
    let reject = |bytes: &[u8], extra: &[&str], status: &str| {
        fs::write(dir.join("candidate"), bytes).unwrap();
        let report: Value =
            serde_json::from_slice(&run(&[&build[..], &required, extra].concat(), false)).unwrap();
        assert!(!dir.join("release").exists());
        assert_eq!(report["source_proof"]["status"], "passed");
        assert_eq!(report["source_sha256"], original["source_sha256"]);
        assert_eq!(report["baseline_sha256"], original["baseline_sha256"]);
        assert_eq!(report["executables_validated"], false);
        let artifact = &report["artifacts"][0];
        assert_eq!(artifact["path"], "program");
        assert_eq!(artifact["target"], "native");
        assert_eq!(artifact["sha256"], format!("{:x}", Sha256::digest(bytes)));
        assert_eq!(artifact["execution"], "not-run");
        assert_eq!(artifact["translation_validation"], status);
        assert_eq!(artifact["source_proof"], "passed");
        assert_eq!(artifact["certificate_replay"], "not-run");
        assert_eq!(
            artifact["translation_timeout_ms"],
            if status == "timed-out" {
                Value::from(0)
            } else {
                Value::Null
            }
        );
        report
    };
    let multi = reject(
        &elf,
        &["--target", "native", "--target", "linux-arm64"],
        "passed",
    );
    let arm = &multi["artifacts"][1];
    assert_eq!(arm["path"], "linux-arm64/program");
    assert_eq!(arm["target"], "linux-arm64");
    assert_eq!(arm["translation_validation"], "unsupported");
    let mut wrong = elf.clone();
    let literal = wrong
        .windows(4)
        .position(|w| w == 213u32.to_le_bytes())
        .unwrap();
    wrong[literal] = 214;
    let failed = reject(&wrong, &[], "failed");
    assert_eq!(failed["artifacts"][0]["expected"], 213);
    assert_eq!(failed["artifacts"][0]["actual"], "214\n");
    let branch = wrong
        .windows(4)
        .position(|w| w == [0x85, 0xc0, 0x0f, 0x85])
        .unwrap();
    wrong[branch + 4..branch + 8].copy_from_slice(&(-8i32).to_le_bytes());
    reject(&wrong, &[], "incomplete");
    run(
        &[
            &build[..],
            &["original", "--require-translation-validation"],
        ]
        .concat(),
        false,
    );
    assert_eq!(fs::read(dir.join("original/program")).unwrap(), elf);
    assert_eq!(fs::read(dir.join("original/build.json")).unwrap(), manifest);
    reject(
        &elf,
        &["--backend", "direct", "--translation-timeout-ms", "0"],
        "timed-out",
    );
}

#[test]
#[ignore = "requires Z3"]
fn validate_final_elf_against_the_same_source_after_an_instruction_change() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let run = |args: &[&str], ok| gilt(dir, args, ok);
    for (name, body) in [("echo", "x"), ("fixed", "213")] {
        let source = format!("{name}.gilt");
        let baseline = format!("{name}.json");
        let binary = format!("{name}/program");
        fs::write(
            dir.join(&source),
            format!("fn {name}(x: u8) -> u8 ensures result == {body}; {{ {body} }}"),
        )
        .unwrap();
        reviewed(&dir.join(&baseline), &[name]);
        let mut build: Value = serde_json::from_slice(&run(
            &[
                "build",
                &source,
                "--baseline",
                &baseline,
                "--backend",
                "direct",
                "--out",
                name,
                "--require-translation-validation",
            ],
            true,
        ))
        .unwrap();
        let check = |success| -> Value {
            serde_json::from_slice(&run(&["validate-translation", &source, &binary], success))
                .unwrap()
        };
        let manifest = dir.join(name).join("build.json");
        let original = fs::read(&manifest).unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&original).unwrap(), build);
        assert_eq!(build["source_proof"]["status"], "passed");
        assert_eq!(build["executables_validated"], true);
        let artifact = &build["artifacts"][0];
        assert_eq!(artifact["translation_validation"], "passed");
        assert_eq!(artifact["inputs_checked"], 256);
        assert_eq!(artifact["execution"], "not-run");
        let passed = check(true);
        assert_eq!(fs::read(&manifest).unwrap(), original);
        assert_eq!(passed["translation_validation"], "passed");
        assert_eq!(passed["inputs_checked"], 256);
        assert_eq!(passed["sha256"], build["artifacts"][0]["sha256"]);
        assert_eq!(passed["source_sha256"], build["source_sha256"]);
        assert_eq!(passed["execution"], "not-run");
        assert_eq!(passed["source_proof"], "not-run");
        let path = dir.join(&binary);
        if name == "echo" {
            fs::write(
                dir.join("restricted.gilt"),
                "fn echo(x: u8) -> u8 requires x > 0; ensures result == x; { x }",
            )
            .unwrap();
            let unsupported: Value = serde_json::from_slice(&run(
                &["validate-translation", "restricted.gilt", &binary],
                false,
            ))
            .unwrap();
            assert_eq!(unsupported["translation_validation"], "unsupported");
            assert_eq!(unsupported["inputs_checked"], 0);
        } else {
            let mut elf = fs::read(&path).unwrap();
            let literal = elf
                .windows(4)
                .position(|w| w == 213u32.to_le_bytes())
                .unwrap();
            elf[literal] = 214;
            fs::write(&path, &elf).unwrap();
            let refreshed = format!("{:x}", Sha256::digest(&elf));
            build["artifacts"][0]["sha256"] = refreshed.clone().into();
            fs::write(&manifest, serde_json::to_vec(&build).unwrap()).unwrap();
            let failed = check(false);
            assert_ne!(passed["sha256"], refreshed);
            assert_eq!(failed["sha256"], refreshed);
            assert_eq!(failed["translation_validation"], "failed");
            assert_eq!(failed["function"], "fixed");
            assert_eq!(failed["input"], 0);
            assert_eq!(failed["expected"], 213);
            assert_eq!(failed["actual"], "214\n");
            let branch = elf
                .windows(4)
                .position(|w| w == [0x85, 0xc0, 0x0f, 0x85])
                .unwrap();
            elf[branch + 4..branch + 8].copy_from_slice(&(-8i32).to_le_bytes());
            fs::write(&path, &elf).unwrap();
            assert_eq!(check(false)["translation_validation"], "incomplete");
        }
        fs::write(path, b"\x7fELF").unwrap();
        assert_eq!(check(false)["translation_validation"], "unsupported");
    }
}
