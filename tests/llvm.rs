use std::{fs, path::Path, process::Command};

#[test]
fn build_cache_key_does_not_enable_llvm_integers() {
    let proof = gilt::symbolic::prove_build(
        "fn widen(n: u16) -> u64 { convert<u64>(n) }",
        "{}",
        "unused",
        gilt::symbolic::BuildOptions {
            cache_key: "native:llvm:None:None:example",
            native_c: false,
        },
    );
    assert_eq!(proof.report.diagnostics[0].code, "unsupported");
    assert_eq!(
        proof.report.diagnostics[0].message,
        "code generation does not support `u16`"
    );
}

#[test]
#[ignore = "requires Z3, GCC and Clang"]
fn transfer_release_builds_preserve_balances_and_reject_a_faulty_debit() {
    use sha2::{Digest, Sha256};
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let baseline = "examples/transfer.contracts.json";
    let digest = format!("{:x}", Sha256::digest(fs::read(baseline).unwrap()));
    let source = include_str!("../examples/transfer.proof").replace(
        "    ((authorized && (amount <= sender)) && (amount <= (18446744073709551615 - recipient)))\n}",
        "    authorized && amount <= sender && amount <= 18446744073709551615 - recipient && (amount == 0 || sender / amount > 0) && recipient + amount >= recipient\n}",
    );
    assert!(source.contains("sender / amount"));
    let policy = dir.join("transfer.gilt");
    let max = u64::MAX;
    let mut input = String::new();
    let mut expected = String::new();
    for (sender, recipient, amount, auth, permit, debit, credit) in [
        (100, 20, 30, 1, 1, 70, 50),
        (100, 20, 30, 0, 0, 100, 20),
        (0, 0, 1, 1, 0, 0, 0),
        (max, max, 1, 1, 0, max, max),
        (max, max, 0, 1, 1, max, max),
        (max, 0, max, 1, 1, 0, max),
        (1 << 63, (1 << 63) - 1, 1 << 63, 1, 1, 0, max),
    ] {
        for (index, result) in [permit, debit, credit, 1].into_iter().enumerate() {
            input.push_str(&format!("{index} {sender} {recipient} {amount} {auth}\n"));
            expected.push_str(&format!("{result}\n"));
        }
    }
    for (backend, flags) in [("c", &[][..]), ("llvm", &["--backend", "llvm"])] {
        let out = dir.join(backend);
        let build = || {
            Command::new(env!("CARGO_BIN_EXE_gilt"))
                .arg("build")
                .arg(&policy)
                .args(["--baseline", baseline])
                .args(flags)
                .arg("--out")
                .arg(&out)
                .output()
                .unwrap()
        };
        fs::write(
            &policy,
            source.replace(
                "{ (sender - amount) } else { sender }\n}",
                "{ if amount == 9223372036854775808 { sender } else { sender - amount } } else { sender }\n}",
            ),
        )
        .unwrap();
        let bad = build();
        assert_eq!(bad.status.code(), Some(1), "{backend}: {bad:?}");
        let failure: serde_json::Value = serde_json::from_slice(&bad.stdout).unwrap();
        assert!(
            failure["functions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["name"] == "debit" && f["counterexample_replayed"] == true),
            "{failure}"
        );
        assert!(!out.exists());
        fs::write(&policy, &source).unwrap();
        let good = build();
        assert!(good.status.success(), "{backend}: {good:?}");
        let receipt: serde_json::Value =
            serde_json::from_slice(&fs::read(out.join("build.json")).unwrap()).unwrap();
        assert_eq!(receipt["baseline_sha256"], digest);
        assert_eq!(receipt["source_proof"]["status"], "passed");
        assert_eq!(receipt["artifacts"][0]["backend"], backend);
        assert_eq!(receipt["artifacts"][0]["execution"], "not-run");
        assert_eq!(receipt["artifacts"][0]["translation_validation"], "not-run");
        assert_eq!(
            receipt["artifacts"][0]["sha256"],
            format!(
                "{:x}",
                Sha256::digest(fs::read(out.join("program")).unwrap())
            )
        );
        let output = run(&out, "program", &input);
        assert!(output.status.success(), "{backend}: {output:?}");
        assert_eq!(output.stdout, expected.as_bytes(), "{backend}");
        for bad in ["0 0 0 0 2", "0 18446744073709551616 0 0 1", "3 0 0 0", "4"] {
            assert_eq!(
                run(&out, "program", bad).status.code(),
                Some(4),
                "{backend}: {bad}"
            );
        }
    }
}

fn build(dir: &Path, body: &str) -> std::process::Output {
    let source = |body: &str| format!("fn select(x: u8) -> u8 ensures result <= 255; {{ {body} }}");
    fs::write(dir.join("select.gilt"), source("x")).unwrap();
    let gilt = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap()
    };
    let baseline = gilt(&["baseline", "select.gilt", "--out", "trusted.json"]);
    assert!(baseline.status.success(), "{baseline:?}");
    fs::write(dir.join("select.gilt"), source(body)).unwrap();
    gilt(&[
        "build",
        "select.gilt",
        "--baseline",
        "trusted.json",
        "--backend",
        "llvm",
        "--out",
        "app",
    ])
}

fn compile(dir: &Path, level: &str) {
    let output = Command::new("clang")
        .current_dir(dir)
        .args([&format!("-{level}"), "program.ll", "-o", level])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}

fn run(dir: &Path, binary: &str, input: &str) -> std::process::Output {
    let path = dir.join("input");
    fs::write(&path, input).unwrap();
    Command::new(dir.join(binary))
        .stdin(fs::File::open(path).unwrap())
        .output()
        .unwrap()
}

#[test]
#[ignore = "requires Z3 and Clang"]
fn packet_and_temperature_match_every_input_at_both_optimization_levels() {
    use std::fmt::Write;
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let reviewed = "fn packet(n: u16) -> i16
        ensures if n <= 255 { result == n } else { result == -1 };
        { if n > 255 { -1 } else { convert<i16>(n) } }
        fn adjust(x: i8, delta: i8) -> i16
        ensures if x + delta < -128 || x + delta > 127 { result == -129 }
                else { result == x + delta };
        {
            if convert<i16>(x) + convert<i16>(delta) >= -128 &&
               convert<i16>(x) + convert<i16>(delta) <= 127 {
                convert<i16>(x) + convert<i16>(delta)
            } else { -129 }
        }";
    fs::write(dir.join("reviewed.gilt"), reviewed).unwrap();
    let gilt = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap()
    };
    let baseline = gilt(&["baseline", "reviewed.gilt", "--out", "trusted.json"]);
    assert!(baseline.status.success(), "{baseline:?}");
    let source = "fn packet(n: u16) -> i16
        ensures if n <= 255 { result == n } else { result == -1 };
        { if n <= 255 { convert<i16>(convert<u8>(n)) } else { -1 } }
        fn adjust(x: i8, delta: i8) -> i16
        ensures if x + delta < -128 || x + delta > 127 { result == -129 }
                else { result == x + delta };
        { if convert<i16>(x) + convert<i16>(delta) < -128 ||
            convert<i16>(x) + convert<i16>(delta) > 127 { -129 }
            else { convert<i16>(x + delta) } }";
    let build = |source: &str| {
        fs::write(dir.join("policy.gilt"), source).unwrap();
        gilt(&[
            "build",
            "policy.gilt",
            "--baseline",
            "trusted.json",
            "--backend",
            "llvm",
            "--out",
            "app",
        ])
    };
    let app = dir.join("app");
    for (name, candidate) in [
        (
            "packet",
            source.replace("if n <= 255 { convert", "if true { convert"),
        ),
        ("adjust", source.replace("> 127 { -129 }", "> 127 { -128 }")),
    ] {
        let faulty = build(&candidate);
        assert_eq!(faulty.status.code(), Some(1), "{faulty:?}");
        let report: serde_json::Value = serde_json::from_slice(&faulty.stdout).unwrap();
        assert!(
            report["functions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["name"] == name && f["counterexample_replayed"] == true),
            "{report}"
        );
        assert!(!app.exists());
    }
    let good = build(source);
    assert!(good.status.success(), "{good:?}");
    compile(&app, "O0");
    let mut input = String::new();
    let mut expected = String::new();
    for n in 0..=u16::MAX {
        writeln!(input, "0 {n}").unwrap();
        writeln!(expected, "{}", u8::try_from(n).map_or(-1, i16::from)).unwrap();
    }
    for x in i8::MIN..=i8::MAX {
        for delta in i8::MIN..=i8::MAX {
            writeln!(input, "1 {x} {delta}").unwrap();
            writeln!(expected, "{}", x.checked_add(delta).map_or(-129, i16::from)).unwrap();
        }
    }
    for binary in ["O0", "program"] {
        let output = run(&app, binary, &input);
        assert!(output.status.success(), "{binary}: {}", output.status);
        let actual = String::from_utf8(output.stdout).unwrap();
        assert_eq!(actual.lines().count(), expected.lines().count());
        for ((request, want), got) in input.lines().zip(expected.lines()).zip(actual.lines()) {
            assert_eq!(got, want, "{binary}: {request}");
        }
    }
}

#[test]
#[ignore = "requires Clang"]
fn integer_calls_and_evaluated_traps_at_both_optimization_levels() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let mut program = gilt::syntax::parse(
        "fn small(x: i8) -> i8 { x }
         fn widen(x: i8) -> i64 { convert<i64>(small(x)) }
         fn length(n: u16) -> u64 { convert<u64>(n) }
         fn word(n: u32) -> i64 { convert<i64>(n) }
         fn narrow(x: i64) -> i16 { convert<i16>(x) }
         fn flip(x: i32) -> i32 { -x }
         fn div(a: i64, b: i64) -> i64 { a / b }
         fn rem(a: i64, b: i64) -> i64 { a % b }
         fn neg(x: i64) -> i64 { if x == -9223372036854775808 { x } else { -x } }
         fn signed(x: u64) -> i64 { convert<i64>(x) }
         fn unsigned(x: i64) -> u64 { convert<u64>(x) }
         fn shift(x: i8) -> i8 { (x + 1) - 1 }
         fn product(x: i64) -> i64 { x * x }
         fn quotient(x: i16) -> i16 { x / -1 }
         fn residue(x: i16) -> i16 { x % -1 }
         fn packet(n: u16) -> u8 { convert<u8>(n) }
         fn fits(x: i8) -> bool { x <= 0 || small(x - 1) >= 0 }
         fn lower(x: i8) -> i8 { (x - 1) + 1 }
         fn square(n: u64) -> u64 { n * n }
         fn widen_packet(n: u16) -> i64 { convert<i64>(packet(n)) }",
    )
    .unwrap();
    gilt::engine::validate(&mut program).unwrap();
    fs::write(dir.join("program.ll"), gilt::llvm::emit(&program).unwrap()).unwrap();
    for level in ["O0", "O2"] {
        compile(dir, level);
        let check = |input: &str, status, expected: &str| {
            let out = run(dir, level, input);
            assert_eq!(out.status.code(), Some(status), "{level} {input}: {out:?}");
            assert_eq!(out.stdout, expected.as_bytes(), "{level} {input}");
        };
        check(" \t\n", 0, "");
        check(
            "0 -128 0 127 1 -128 1 +127 1 -0 2 65535 3 4294967295",
            0,
            "-128\n127\n-128\n127\n0\n65535\n4294967295\n",
        );
        check(
            "4 -32768 4 32767 5 2147483647 5 -2147483647 13 32767 14 -32768",
            0,
            "-32768\n32767\n-2147483647\n2147483647\n-32767\n0\n",
        );
        check(
            "6 -7 3 6 7 -3 6 -7 -3 6 7 3 7 -7 3 7 7 -3 7 -7 -3 7 7 3",
            0,
            "-2\n-2\n2\n2\n-1\n1\n-1\n1\n",
        );
        check(
            "7 -9223372036854775808 -1 8 -9223372036854775808 9 9223372036854775807",
            0,
            "0\n-9223372036854775808\n9223372036854775807\n",
        );
        check("15 255 16 -128 16 127 17 127", 0, "255\n1\n1\n127\n");
        check("19 0 19 128 19 255", 0, "0\n128\n255\n");
        for trap in [
            "4 -32769",
            "4 32768",
            "5 -2147483648",
            "6 -9223372036854775808 -1",
            "6 1 0",
            "7 1 0",
            "9 9223372036854775808",
            "10 -1",
            "11 127",
            "12 -9223372036854775808",
            "13 -32768",
            "15 256",
            "17 -128",
            "18 18446744073709551615",
            "19 256",
        ] {
            check(&format!("1 -1\n{trap}\n1 1"), 3, "-1\n");
        }
        for bad in [
            "0 -129",
            "0 +128",
            "0 --1",
            "0 -",
            "0 -1x",
            "0",
            "0 + 1",
            "2 -0",
            "2 65536",
            "3 4294967296",
            "5 -2147483649",
            "5 2147483648",
            "8 -9223372036854775809",
            "8 9223372036854775808",
            "13 -32769",
            "13 32768",
            "8 -184467440737095516160000000000000000000000",
            "-1",
        ] {
            check(bad, 4, "");
        }
    }
}

#[test]
fn llvm_rejects_tagged_integer_results() {
    let mut program = gilt::syntax::parse("fn packet(n: u16) -> Option<u16> { Some(n) }").unwrap();
    gilt::engine::validate(&mut program).unwrap();
    assert_eq!(
        gilt::llvm::emit(&program).unwrap_err(),
        "llvm: unsupported type `Option<u16>`"
    );
}

#[test]
#[ignore = "requires Z3 and Clang"]
fn only_the_selected_branch_runs_at_both_optimization_levels() {
    let temp = tempfile::tempdir().unwrap();
    let result = build(
        temp.path(),
        "if x < 128 { x * 2 + 1 } else { 255 / (x - 127) }",
    );
    assert!(result.status.success(), "{result:?}");
    let dir = temp.path().join("app");
    compile(&dir, "O0");
    for binary in ["O0", "program"] {
        #[cfg(unix)]
        {
            let failed = Command::new(dir.join(binary))
                .stdin(fs::File::open(&dir).unwrap())
                .output()
                .unwrap();
            assert_eq!(failed.status.code(), Some(1), "{binary}: {failed:?}");
            assert!(failed.stdout.is_empty());
        }
        let output = run(&dir, binary, "0 0\n0 126\n0 127\n0 128\n0 129\n0 255\n");
        assert!(output.status.success(), "{binary}: {output:?}");
        assert_eq!(output.stdout, b"1\n253\n255\n255\n127\n1\n", "{binary}");
    }
}

#[test]
#[ignore = "requires Z3 and Clang"]
fn checked_intermediates_trap_at_both_optimization_levels() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let body = "if x == 255 { (x + 1) - 1 }
        else { if x == 0 { (x - 1) + 1 }
        else { if x == 128 { (x * 2) / 2 }
        else { if x == 1 { 0 / (x - 1) }
        else { if x == 2 { 0 % (x - 2) }
        else { x } } } } }";
    let result = build(dir, body);
    assert_eq!(result.status.code(), Some(1), "{result:?}");
    assert!(String::from_utf8_lossy(&result.stdout).contains("arithmetic"));
    assert!(!dir.join("app").exists());
    let source = fs::read_to_string(dir.join("select.gilt")).unwrap();
    let mut program = gilt::syntax::parse(&source).unwrap();
    gilt::engine::validate(&mut program).unwrap();
    fs::write(dir.join("program.ll"), gilt::llvm::emit(&program).unwrap()).unwrap();
    for level in ["O0", "O2"] {
        compile(dir, level);
        for x in [0, 1, 2, 128, 255] {
            let output = run(dir, level, &format!("0 254\n0 {x}\n"));
            assert_eq!(output.status.code(), Some(3), "{level} {x}: {output:?}");
            assert_eq!(output.stdout, b"254\n", "{level} {x}");
        }
    }
}

#[test]
fn unsupported_decreases_points_only_to_the_clause() {
    let source = include_str!("../examples/tail.gilt");
    let mut program = gilt::syntax::parse(source).unwrap();
    gilt::engine::validate(&mut program).unwrap();
    let clause = "decreases n;";
    let start = source.find(clause).unwrap();
    assert_eq!(
        gilt::llvm::emit(&program).unwrap_err(),
        format!(
            "llvm: unsupported decreases in `swap` at bytes {start}..{}",
            start + clause.len()
        )
    );
}

#[test]
#[ignore = "requires Z3 and Clang"]
fn unsupported_precondition_stops_publication() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(
        dir.join("dec.gilt"),
        "fn dec(x: u8) -> u8 requires x > 0; ensures result == x - 1; { x - 1 }",
    )
    .unwrap();
    let gilt = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap()
    };
    fs::write(
        dir.join("reviewed.gilt"),
        "fn dec(x:u8)->u8 requires x>0; ensures result==x-1; {x-1}",
    )
    .unwrap();
    let baseline = gilt(&["baseline", "reviewed.gilt", "--out", "trusted.json"]);
    assert!(baseline.status.success(), "{baseline:?}");
    let result = gilt(&[
        "build",
        "dec.gilt",
        "--baseline",
        "trusted.json",
        "--backend",
        "llvm",
        "--out",
        "app",
    ]);
    assert_eq!(result.status.code(), Some(2), "{result:?}");
    assert!(String::from_utf8_lossy(&result.stderr).contains("llvm: unsupported requires"));
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("`dec` at bytes 29..34"),
        "{result:?}"
    );
    assert!(!dir.join("app").exists());
}

#[test]
#[ignore = "requires Z3 and Clang"]
fn compound_conditions_skip_unsafe_byte_operations() {
    let temp = tempfile::tempdir().unwrap();
    let result = build(temp.path(), "if x > 0 && 255 / x > 1 { x + 1 } else { x }");
    assert!(result.status.success(), "{result:?}");
    let output = run(temp.path(), "app/program", "0 0\n0 1\n0 255\n");
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"0\n2\n255\n");
}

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
    let input: String = (0..256).map(|x| format!("0 {x}\n")).collect();
    let output = run(temp.path(), "app/program", &input);
    assert!(output.status.success());
    let expected: String = (0..=125)
        .rev()
        .cycle()
        .take(256)
        .map(|x| format!("{}\n", 2 * x + 1))
        .collect();
    assert_eq!(output.stdout, expected.as_bytes());
    for bad in ["0 256", "0", "1 0", "0 -1"] {
        assert_eq!(run(temp.path(), "app/program", bad).status.code(), Some(4));
    }
}
