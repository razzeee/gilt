#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::{
    fmt::Write,
    fs,
    path::Path,
    process::{Command, Output, Stdio},
    sync::Mutex,
};

static EXECUTABLE_WRITE_OR_SPAWN: Mutex<()> = Mutex::new(());

fn output(command: &mut Command) -> Output {
    let child = {
        let _guard = EXECUTABLE_WRITE_OR_SPAWN.lock().unwrap();
        command
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    child.wait_with_output().unwrap()
}

fn build(dir: &Path, reviewed: &str, source: &str) -> Output {
    let baseline = dir.join("contracts.json");
    let program = gilt::syntax::parse(reviewed).unwrap();
    fs::write(
        &baseline,
        serde_json::to_vec(&gilt::baseline::snapshot(&program)).unwrap(),
    )
    .unwrap();
    build_candidate(dir, source, "app")
}

fn build_candidate(dir: &Path, source: &str, out: &str) -> Output {
    let input = dir.join("policy.gilt");
    fs::write(&input, source).unwrap();
    output(
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .stdin(Stdio::null())
            .arg("build")
            .arg(input)
            .arg("--baseline")
            .arg(dir.join("contracts.json"))
            .args(["--backend", "direct", "--out"])
            .arg(dir.join(out)),
    )
}

fn check_direct_builds(
    dir: &Path,
    reviewed: &str,
    source: &str,
    faulty: &str,
) -> serde_json::Value {
    let built = build(dir, reviewed, source);
    assert!(built.status.success(), "{built:?}");
    let success: serde_json::Value = serde_json::from_slice(&built.stdout).unwrap();
    assert_eq!(success["source_proof"]["status"], "passed");
    let binary = dir.join("app/program");
    let original = fs::read(&binary).unwrap();
    let rejected = build_candidate(dir, faulty, "rejected");
    assert_eq!(rejected.status.code(), Some(1), "{rejected:?}");
    let report: serde_json::Value = serde_json::from_slice(&rejected.stdout).unwrap();
    assert_eq!(report["baseline_sha256"], success["baseline_sha256"]);
    let error = &report["diagnostics"][0];
    assert_eq!(error["code"], "postcondition", "{report}");
    assert!(!dir.join("rejected").exists());
    assert_eq!(fs::read(binary).unwrap(), original);
    error.clone()
}

fn run(dir: &Path, input: &str) -> Output {
    let path = dir.join("input");
    fs::write(&path, input).unwrap();
    output(Command::new(dir.join("app/program")).stdin(fs::File::open(path).unwrap()))
}

fn run_unverified(dir: &Path, source: &str, input: &str) -> Output {
    use std::os::unix::fs::PermissionsExt;

    let mut program = gilt::syntax::parse(source).unwrap();
    gilt::engine::validate(&mut program).unwrap();
    let bytes = gilt::runtime::direct(&program).unwrap();
    fs::create_dir(dir.join("app")).unwrap();
    let binary = dir.join("app/program");
    {
        let _guard = EXECUTABLE_WRITE_OR_SPAWN.lock().unwrap();
        fs::write(&binary, &bytes).unwrap();
    }
    assert_eq!(fs::read(&binary).unwrap(), bytes);
    fs::set_permissions(binary, fs::Permissions::from_mode(0o755)).unwrap();
    run(dir, input)
}

#[test]
#[ignore = "requires Z3"]
fn verified_direct_packet_length_preserves_the_reviewed_boundary() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let reviewed = "fn packet_length(length: u16) -> Option<u8>
        ensures match result { None => (length > 255), Some(byte) => (byte == length) };
        { if length > 255 { None } else { Some(convert<u8>(length)) } }";
    let source = include_str!("../examples/packet_length.gilt");
    let faulty = source.replace("length <= 255", "length < 255");
    let error = check_direct_builds(dir, reviewed, source, &faulty);
    assert_eq!(error["counterexample"]["length"], 255);
    let output = run(dir, "0 255\n0 256");
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"1 255\n0 0\n");
    let output = run(dir, "0 255\n0 65536");
    assert_eq!(output.status.code(), Some(4), "{output:?}");
    assert_eq!(output.stdout, b"1 255\n");
}

#[test]
fn direct_packet_length_returns_a_byte_only_through_255() {
    let temp = tempfile::tempdir().unwrap();
    let output = run_unverified(
        temp.path(),
        include_str!("../examples/packet_length.gilt"),
        "0 0\n0 255\n0 256\n0 65535",
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"1 0\n1 255\n0 0\n0 0\n");
    for bad in ["0 -1", "0 65536"] {
        let output = run(temp.path(), bad);
        assert_eq!(output.status.code(), Some(4), "{bad}: {output:?}");
        assert!(output.stdout.is_empty());
    }
}

#[test]
#[ignore = "requires Z3"]
fn verified_direct_flip_preserves_signed_and_unsigned_payloads() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let reviewed = "fn flip(x: Result<i8, u8>) -> Result<u8, i8>
        ensures match result {
            Ok(b) => match x { Ok(n) => false, Err(y) => b == y },
            Err(n) => match x { Ok(y) => n == y, Err(b) => false }
        };
        { match x { Ok(n) => Err(n), Err(b) => Ok(b) } }";
    let source = reviewed.replace(
        "Ok(n) => Err(n), Err(b) => Ok(b)",
        "Err(b) => Ok(b), Ok(n) => Err(n)",
    );
    let faulty = source.replace(
        "Ok(n) => Err(n)",
        "Ok(n) => Err(if n == -128 { 0 } else { n })",
    );
    let error = check_direct_builds(dir, reviewed, &source, &faulty);
    assert_eq!(
        error["counterexample"]["x"],
        serde_json::json!({"case": "Ok", "payload": -128})
    );
    let output = run(dir, "0 0 -128\n0 1 255");
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"1 -128\n0 255\n");
    for bad in ["0 2 0", "0 0 -129", "0 0 128", "0 1 -1", "0 1 256"] {
        let output = run(dir, &format!("0 0 -128\n0 1 255\n{bad}"));
        assert_eq!(output.status.code(), Some(4), "{bad}: {output:?}");
        assert_eq!(output.stdout, b"1 -128\n0 255\n", "{bad}");
    }
}

#[test]
fn direct_calls_select_signedness_by_tag_before_dispatch() {
    let source = "
        fn flip(x: Result<i8, u8>) -> Result<u8, i8> {
            match x { Err(b) => Ok(b), Ok(n) => Err(n) }
        }
        fn forward(a: u16, x: Result<i8, u8>, b: u16) -> Result<u8, i8> {
            if a < b { flip(x) } else { Ok(0) }
        }
        fn wide(x: Result<i64, u64>) -> Result<i64, u64> { x }
        fn trap(x: Option<i16>, n: i16) -> i16 { n / 0 }
        fn sum(x: Option<i16>, y: Result<i8, u8>) -> i16 {
            match x {
                None => 0,
                Some(n) => n + match flip(y) {
                    Ok(b) => convert<i16>(b), Err(m) => convert<i16>(m)
                }
            }
        }";
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let output = run_unverified(
        dir,
        source,
        "1 1 0 -128 2\n1 1 1 255 2\n0 0 127\n0 1 0\n2 0 -9223372036854775808\n2 1 18446744073709551615\n4 1 -10 0 -1\n4 1 -10 1 255\n4 0 0 0 0",
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        output.stdout,
        b"1 -128\n0 255\n1 127\n0 0\n0 -9223372036854775808\n1 18446744073709551615\n-11\n245\n0\n"
    );
    assert_eq!(run(dir, "3 1 -32768 1").status.code(), Some(3));
    for bad in [
        "0 0 -129",
        "0 0 128",
        "0 1 -1",
        "0 1 256",
        "0 2 0",
        "0 -1 0",
        "2 0 9223372036854775808",
        "2 0 -9223372036854775809",
        "2 1 18446744073709551616",
        "3 2 0 1",
        "3 0 1 1",
        "3 1 -32769 1",
        "3 1 32768 1",
        "3 1 -",
        "3 1",
    ] {
        let output = run(dir, bad);
        assert_eq!(output.status.code(), Some(4), "{bad}: {output:?}");
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn direct_calls_check_signed_inputs_before_converting() {
    let source = "fn read(x: i16, limit: u64) -> u64
        requires x >= 0 && x <= limit; { convert<u64>(x) }
        fn adjusted(x: i8, limit: u64) -> u64 {
            if x < 0 { limit } else { read(convert<i16>(x), limit) }
        }";
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let output = run_unverified(
        dir,
        source,
        "1 -128 18446744073709551615\n1 127 18446744073709551615\n0 +0 0",
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"18446744073709551615\n127\n0\n");
    for bad in ["0 -1 18446744073709551615", "1 127 126", "0 32768 65535"] {
        let output = run(dir, bad);
        assert_eq!(output.status.code(), Some(4), "{bad}: {output:?}");
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn checked_integers_stop_before_printing_the_faulting_result() {
    let source = "fn negate(x: i8) -> i8 { -x }
        fn quotient(x: i64, y: i64) -> i64 { x / y }
        fn remainder(x: i64, y: i64) -> i64 { x % y }
        fn multiply(x: u32, y: u32) -> u32 { x * y }
        fn add(x: i16, y: i16) -> i16 { x + y }
        fn subtract(x: i32, y: i32) -> i32 { x - y }
        fn narrow(x: i64) -> u16 { convert<u16>(x) }
        fn signed(x: u64) -> i64 { convert<i64>(x) }
        fn small(x: i8) -> i8 { x / -1 }
        fn opposite(x: i64) -> i64 { -x }
        fn product(x: i64, y: i64) -> i64 { x * y }
        fn guard(x: i64) -> bool { x == 0 || (x != -1 && -9223372036854775808 / x < 0) }";
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let output = run_unverified(
        dir,
        source,
        "0 -127\n1 -7 3\n2 -7 3\n2 -9223372036854775808 -1\n3 65535 65537\n4 -32768 0\n5 -2147483648 0\n6 65535\n7 9223372036854775807\n8 127\n9 0\n10 -2 3\n11 0\n11 -1\n11 1",
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"127\n-2\n-1\n0\n4294967295\n-32768\n-2147483648\n65535\n9223372036854775807\n-127\n0\n-6\n1\n0\n1\n");
    for bad in [
        "0 -128",
        "1 -9223372036854775808 -1",
        "1 1 0",
        "2 1 0",
        "3 4294967295 4294967295",
        "4 32767 1",
        "5 -2147483648 1",
        "6 -1",
        "6 65536",
        "7 18446744073709551615",
        "8 -128",
        "9 -9223372036854775808",
        "10 -9223372036854775808 -1",
    ] {
        let output = run(dir, &format!("0 2\n{bad}"));
        assert_eq!(output.status.code(), Some(3), "{bad}: {output:?}");
        assert_eq!(output.stdout, b"-2\n", "{bad}");
    }
}

#[test]
#[ignore = "requires Z3"]
fn nested_calls_preserve_guards_and_checked_arithmetic() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let reviewed = "fn first(x: u8, y: u8) -> u8 ensures result == x; { x }
        fn ratio(x: u8) -> u8 ensures result == (if x == 0 { 0 } else { 255 / x });
        { if x == 0 { 0 } else { 255 / x } }
        fn guarded(enabled: bool, x: u8) -> u8
        ensures result == (if enabled && x != 0 { 255 / x } else { 0 });
        { if enabled { ratio(x) } else { 0 } }";
    let source = reviewed.replace(
        "if enabled { ratio(x) } else { 0 }",
        "if enabled && x != 0 { first(ratio(first(x, 0)), 1 / x) } else { 0 }",
    );
    let built = build(dir, reviewed, &source);
    assert!(built.status.success(), "{built:?}");
    let mut input = String::new();
    let mut expected = String::new();
    for x in 0..=255u8 {
        let ratio = 255u8.checked_div(x).unwrap_or(0);
        writeln!(input, "1 {x}\n2 0 {x}\n2 1 {x}").unwrap();
        writeln!(expected, "{ratio}\n0\n{ratio}").unwrap();
    }
    let output = run(dir, &input);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, expected.as_bytes());
    let faulty = source.replace("{ if enabled && x != 0", "{ if enabled");
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let rejected = build(dir, reviewed, &faulty);
    assert_eq!(rejected.status.code(), Some(1), "{rejected:?}");
    let report: serde_json::Value = serde_json::from_slice(&rejected.stdout).unwrap();
    assert_eq!(report["diagnostics"][0]["code"], "arithmetic");
    assert_eq!(report["diagnostics"][0]["counterexample"]["x"], 0);
    assert!(!dir.join("app").exists());
    let output = run_unverified(dir, &faulty, "2 0 0\n2 1 1\n2 1 0\n");
    assert_eq!(output.stdout, b"0\n255\n");
    assert_eq!(output.status.code(), Some(3));
}

#[test]
#[ignore = "requires Z3"]
fn publication_policy_covers_every_active_epoch_and_ticket() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let reviewed = "fn publish(active: bool, epoch: u8, ticket: u8) -> bool
        ensures result == (active && epoch == ticket);
        { active && epoch == ticket }";
    let source = reviewed.replace(
        "{ active && epoch == ticket }",
        "{ if !active || epoch < ticket { false } else { epoch <= ticket } }",
    );
    let built = build(dir, reviewed, &source);
    assert!(built.status.success(), "{built:?}");
    let mut input = String::new();
    let mut expected = Vec::new();
    for active in 0..=1 {
        for epoch in 0..=255 {
            for ticket in 0..=255 {
                writeln!(input, "0 {active} {epoch} {ticket}").unwrap();
                expected.push(active == 1 && epoch == ticket);
            }
        }
    }
    let output = run(dir, &input);
    assert!(output.status.success());
    assert_eq!(output.stdout.len(), 131_072 * 2);
    for ((case, publish), decision) in input
        .lines()
        .zip(expected)
        .zip(output.stdout.as_chunks::<2>().0)
    {
        assert_eq!(decision, if publish { b"1\n" } else { b"0\n" }, "{case}");
    }
    for bad in ["0 2 0 0", "0 1 256 0", "0 0 0 256", "0 0 0"] {
        assert_eq!(run(dir, bad).status.code(), Some(4), "{bad}");
    }
}

#[test]
#[ignore = "requires Z3"]
fn full_width_ordering_selects_a_branch_without_truncating_the_result() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let reviewed = "fn difference(x: u64, y: u64) -> u64
        ensures result == (if x < y { y - x } else { x - y });
        { if x >= y { x - y } else { y - x } }";
    let built = build(dir, reviewed, reviewed);
    assert!(built.status.success(), "{built:?}");
    let output = run(
        dir,
        "0 0 18446744073709551615\n0 9223372036854775808 1\n0 1 1\n",
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        output.stdout,
        b"18446744073709551615\n9223372036854775807\n0\n"
    );
}

#[test]
#[ignore = "requires Z3"]
fn mixed_width_guards_keep_byte_limits_and_full_width_values() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let reviewed = "fn choose(x: u8, value: u64) -> u64
        ensures result == (if x == 254 { value } else { 0 });
        { if x < 255 && x + 1 == 255 { value } else { 0 } }";
    let built = build(dir, reviewed, reviewed);
    assert!(built.status.success(), "{built:?}");
    let output = run(dir, "0 255 1\n0 254 18446744073709551615\n0 0 42\n");
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"0\n18446744073709551615\n0\n");
    assert_eq!(run(dir, "0 256 0").status.code(), Some(4));
}

#[test]
#[ignore = "requires Z3"]
fn guarded_division_is_safe_only_when_zero_skips_the_division() {
    let reviewed = "fn guarded(x: u8) -> bool ensures result == (x != 0); { x != 0 }";
    for body in [
        "x != 0 && x / x == 1",
        "!(x == 0 || x / x != 1)",
        "if x == 0 { false } else { x / x == 1 }",
        "if x > 0 { x / x >= 1 } else { false }",
    ] {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let source = reviewed.replace("{ x != 0 }", &format!("{{ {body} }}"));
        let built = build(dir, reviewed, &source);
        assert!(built.status.success(), "{body}: {built:?}");
        let output = run(dir, "0 0\n0 1\n0 255\n");
        assert!(output.status.success(), "{body}: {output:?}");
        assert_eq!(output.stdout, b"0\n1\n1\n", "{body}");
    }

    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let faulty = reviewed.replace("{ x != 0 }", "{ x / x == 1 && x != 0 }");
    let rejected = build(dir, reviewed, &faulty);
    assert!(!rejected.status.success());
    let report: serde_json::Value = serde_json::from_slice(&rejected.stdout).unwrap();
    assert_eq!(report["diagnostics"][0]["code"], "arithmetic");
    assert!(!dir.join("app").exists());
    let output = run_unverified(dir, &faulty, "0 1\n0 0\n");
    assert_eq!(output.stdout, b"1\n");
    assert_eq!(output.status.code(), Some(3));
}
