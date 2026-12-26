use gilt::{engine, native, syntax};

#[test]
#[ignore = "requires gcc; CI runs with --include-ignored"]
fn decimal_runner_checks_token_boundaries_and_full_width_values() {
    use std::{fs, process::Command};
    let mut program =
        syntax::parse("fn id(x: u64) -> u64 { x } fn bit(x: bool) -> bool { x }").unwrap();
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
    for bad in [
        "0 18446744073709551616",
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
