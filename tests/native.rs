use gilt::{engine, native, syntax};

#[test]
#[ignore = "requires gcc; CI runs with --include-ignored"]
fn byte_complement_matches_the_interpreter_and_reports_a_faulty_body() {
    use std::{fs, process::Command};

    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("complement.gilt");
    let out = temp.path().join("native");
    let check = |source: &str| {
        fs::write(&file, source).unwrap();
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .arg("native-check")
            .arg(&file)
            .arg("--out")
            .arg(&out)
            .output()
            .unwrap()
    };
    let source = "fn complement(x: u8) -> u8 ensures result + x == 255; { 255 - x }";
    let faulty = source.replace("255 - x", "254 - x");
    let failure = check(&faulty);
    assert!(!failure.status.success());
    assert!(!out.exists());
    let stderr = String::from_utf8(failure.stderr).unwrap();
    let diagnostic = &gilt::check(&faulty, true).diagnostics[0];
    assert_eq!(diagnostic.code, "postcondition");
    assert_eq!(
        &faulty[diagnostic.start..diagnostic.end],
        "result + x == 255"
    );
    assert!(diagnostic.counterexample.is_some());
    assert!(stderr.contains("result + x == 255"), "{stderr}");
    assert!(
        stderr.contains(&serde_json::to_string(diagnostic).unwrap()),
        "{stderr}"
    );

    let success = check(source);
    assert!(success.status.success(), "{:?}", success.stderr);
    let report: serde_json::Value = serde_json::from_slice(&success.stdout).unwrap();
    assert_eq!(report["admitted_cases"], 256);
    let results = fs::read_to_string(out.join("actual.txt")).unwrap();
    assert!(results.lines().eq((0..=255).rev().map(|x| x.to_string())));
}

#[test]
#[ignore = "requires gcc; CI runs with --include-ignored"]
fn decimal_runner_checks_token_boundaries_and_full_width_values() {
    use std::{fs, process::Command};
    let mut program = syntax::parse(
        "fn id(x: u64) -> u64 { x }
         fn bit(x: bool) -> bool { x }
         fn byte(x: u16) -> u8 requires x <= 255; { convert<u8>(x) }
         fn next(x: uint16) -> u16 requires x < 65535; { x + 1 }
         fn increment(x: uint32) -> u32 requires x < 4294967295; { x + 1 }
         fn narrow(x: u64) -> u32 requires x <= 4294967295; { convert<u32>(x) }",
    )
    .unwrap();
    engine::validate(&mut program).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let c = dir.join("runner.c");
    let bin = dir.join("runner");
    fs::write(&c, native::emit(&program).unwrap()).unwrap();
    native::compile(&c, &bin, &dir.join("log")).unwrap();
    let run = |input: &str| {
        let path = dir.join("input");
        fs::write(&path, input).unwrap();
        Command::new(&bin)
            .stdin(fs::File::open(path).unwrap())
            .output()
            .unwrap()
    };
    let out = run("0\t+000\r\n1 1\n0 18446744073709551615");
    assert!(out.status.success());
    assert_eq!(out.stdout, b"0\n1\n18446744073709551615\n");
    let out = run("2 255\n3 65534");
    assert!(out.status.success());
    assert_eq!(out.stdout, b"255\n65535\n");
    let out = run("4 4294967294\n5 4294967295");
    assert!(out.status.success());
    assert_eq!(out.stdout, b"4294967295\n4294967295\n");
    for trap in ["2 256", "3 65535", "4 4294967295", "5 4294967296"] {
        let out = run(trap);
        assert_eq!(out.status.code(), Some(3), "{trap}");
        assert!(out.stdout.is_empty());
    }
    for bad in [
        "0 18446744073709551616",
        "4 4294967296",
        "4 -1",
        "0 -1",
        "0 1x",
        "4294967296 0",
        "1 2",
        "0",
        "x",
    ] {
        assert_eq!(run(bad).status.code(), Some(4), "{bad}");
    }
}

#[test]
#[ignore = "requires gcc; CI runs with --include-ignored"]
fn signed_native_boundaries() {
    use std::{fs, process::Command};
    let mut program = syntax::parse(
        "fn widen(x: i8) -> i64 { convert<i64>(x) }
         fn narrow(x: i64) -> i16 { convert<i16>(x) }
         fn div(a: i64, b: i64) -> i64 { a / b }
         fn rem(a: i64, b: i64) -> i64 { a % b }
         fn flip(x: i32) -> i32 { -x }
         fn unsigned(x: i64) -> u64 { convert<u64>(x) }
         fn signed(x: u64) -> i64 { convert<i64>(x) }
         fn product(x: i64) -> i64 { x * x }
         fn guard(x: i64) -> i64 { if x == -9223372036854775808 { x } else { -x } }
         fn adjust(x: i8) -> i64 { widen(x + 1) }
         fn small(x: i16) -> i16 { x / -1 }
         fn residue(x: i16) -> i16 { x % -1 }",
    )
    .unwrap();
    engine::validate(&mut program).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(dir.join("runner.c"), native::emit(&program).unwrap()).unwrap();
    let compile = |args: &[&str]| {
        assert!(
            Command::new("gcc")
                .current_dir(dir)
                .args([
                    "-O2",
                    "-fsanitize=undefined",
                    "-fsanitize-undefined-trap-on-error"
                ])
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    };
    compile(&["runner.c", "-o", "runner"]);
    let run = |input: &str, status, expected: &str| {
        let path = dir.join("input");
        fs::write(&path, input).unwrap();
        let out = Command::new(dir.join("runner"))
            .stdin(fs::File::open(path).unwrap())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(status), "{input}: {out:?}");
        assert_eq!(out.stdout, expected.as_bytes(), "{input}");
    };
    run(
        "0 -128 0 127 0 -0 1 -32768 1 +32767 4 -2147483647 9 -128",
        0,
        "-128\n127\n0\n-32768\n32767\n2147483647\n-127\n",
    );
    run(
        "2 -7 3 2 7 -3 2 -7 -3 3 -7 3 3 7 -3 3 -7 -3",
        0,
        "-2\n-2\n2\n-1\n1\n-1\n",
    );
    run(
        "3 -9223372036854775808 -1 8 -9223372036854775808 6 9223372036854775807",
        0,
        "0\n-9223372036854775808\n9223372036854775807\n",
    );
    run("10 32767 11 -32768", 0, "-32767\n0\n");
    for trap in [
        "1 -32769",
        "1 32768",
        "2 -9223372036854775808 -1",
        "2 1 0",
        "3 1 0",
        "4 -2147483648",
        "5 -1",
        "6 9223372036854775808",
        "7 -9223372036854775808",
        "9 127",
        "10 -32768",
    ] {
        run(trap, 3, "");
    }
    for bad in [
        "0 -129",
        "0 +128",
        "0 --1",
        "0 -",
        "0 -1x",
        "4 2147483648",
        "4 -2147483649",
        "10 -32769",
        "10 32768",
        "1 -9223372036854775809",
        "1 9223372036854775808",
        "1 -18446744073709551616",
    ] {
        run(&format!("0 -1\n{bad}"), 4, "-1\n");
    }
    let (library, header) = native::emit_library(&program).unwrap();
    fs::write(dir.join("program.c"), library).unwrap();
    fs::write(dir.join("program.h"), header).unwrap();
    fs::write(
        dir.join("caller.c"),
        r#"
#include "program.h"
int main(void) {
    int64_t n = 41;
    uint64_t u = 42;
    if (gilt_c_v1_widen(-129, &n) != 1 || gilt_c_v1_widen(128, &n) != 1 || n != 41) return 1;
    if (gilt_c_v1_widen(-128, &n) || n != -128) return 2;
    if (gilt_c_v1_div(INT64_MIN, -1, &n) != 3 || n != -128) return 3;
    if (gilt_c_v1_rem(INT64_MIN, -1, &n) || n) return 4;
    if (gilt_c_v1_div(-7, 3, &n) || n != -2) return 5;
    if (gilt_c_v1_narrow(-32768, &n) || n != -32768) return 6;
    if (gilt_c_v1_narrow(-32769, &n) != 3 || n != -32768) return 7;
    if (gilt_c_v1_signed(UINT64_MAX, &n) != 3 || n != -32768) return 8;
    if (gilt_c_v1_unsigned(-1, &u) != 3 || u != 42) return 9;
    if (gilt_c_v1_guard(INT64_MIN, &n) || n != INT64_MIN) return 10;
    if (gilt_c_v1_adjust(-128, &n) || n != -127) return 11;
    if (gilt_c_v1_adjust(127, &n) != 3 || n != -127) return 12;
    if (gilt_c_v1_flip(INT32_MIN, &n) != 3 || gilt_c_v1_flip(0, 0) != 1) return 13;
    if (gilt_c_v1_small(INT16_MIN, &n) != 3 || n != -127) return 14;
    if (gilt_c_v1_residue(INT16_MIN, &n) || n) return 15;
    return 0;
}
"#,
    )
    .unwrap();
    compile(&["-shared", "-fPIC", "program.c", "-o", "libprogram.so"]);
    compile(&[
        "caller.c",
        "-L.",
        "-lprogram",
        "-Wl,-rpath,$ORIGIN",
        "-o",
        "caller",
    ]);
    assert!(Command::new(dir.join("caller")).status().unwrap().success());
}

#[test]
#[ignore = "requires gcc; CI runs with --include-ignored"]
fn packet_length_native_validation_matches_every_length() {
    let temp = tempfile::tempdir().unwrap();
    let out = temp.path().join("packet");
    let report =
        native::validate(include_str!("../examples/packet_length.gilt"), &out, None).unwrap();
    assert_eq!(report.admitted_cases, 65536);
    assert_eq!(
        std::fs::read(out.join("source.gilt")).unwrap(),
        include_bytes!("../examples/packet_length.gilt").as_slice()
    );
    assert!(!out.join("source.proof").exists());
    let actual = std::fs::read_to_string(out.join("actual.txt")).unwrap();
    assert!(actual.lines().eq((0..=65535).map(|length| {
        if length <= 255 {
            format!("1 {length}")
        } else {
            "0 0".into()
        }
    })));
}

#[test]
#[ignore = "requires gcc; CI runs with --include-ignored"]
fn finite_native_artifact_matches_every_admitted_input() {
    let temp = tempfile::tempdir().unwrap();
    let report = native::validate(
        include_str!("../examples/native.proof"),
        &temp.path().join("native"),
        None,
    )
    .unwrap();
    assert_eq!(report.admitted_cases, 256 + 32896 + 65536 + 512);
    assert_eq!(report.status, "passed");
}

#[test]
#[ignore = "requires gcc; CI runs with --include-ignored"]
fn wrong_native_translation_is_rejected() {
    let source = "fn identity(x: u8) -> u8 ensures result == x; { x }";
    let mut program = syntax::parse(source).unwrap();
    engine::validate(&mut program).unwrap();
    let emitted = native::emit(&program).unwrap();
    let mutated = emitted.replace("return a0;", "return 0;");
    assert_ne!(emitted, mutated);
    let temp = tempfile::tempdir().unwrap();
    let error = native::validate(source, &temp.path().join("bad"), Some(&mutated)).unwrap_err();
    assert!(error.contains("mismatch"), "{error}");
    assert!(!temp.path().join("bad/report.json").exists());
}

#[test]
fn unsupported_or_unproved_native_inputs_fail_closed() {
    for source in [
        "fn identity(x: u64) -> u64 { x }",
        "fn bad(x: u8) -> u8 { x + 1 }",
        "fn large(a: u8, b: u8, c: u8) -> u8 { a }",
    ] {
        let temp = tempfile::tempdir().unwrap();
        assert!(native::validate(source, &temp.path().join("no"), None).is_err());
        assert!(!temp.path().join("no").exists());
    }
}

#[test]
#[ignore = "requires gcc; CI runs with --include-ignored"]
fn checked_arithmetic_calls_and_short_circuit_match_the_oracle() {
    let source = "fn sub(a: u8, b: u8) -> u8 requires a >= b; ensures result == a - b; { a - b }
        fn mul(a: u8, b: u8) -> u8 requires a * b <= 255; ensures result == a * b; { a * b }
        fn rem(a: u8, b: u8) -> u8 requires b > 0; ensures result == a % b; { a % b }
        fn guard(a: u8) -> bool ensures result; { (a == 0) || (a / a == 1) }
        fn call(a: u8) -> u8 ensures result == a; { sub(a, 0) }";
    let temp = tempfile::tempdir().unwrap();
    let report = native::validate(source, &temp.path().join("operators"), None).unwrap();
    assert!(report.admitted_cases > 90000);
}
