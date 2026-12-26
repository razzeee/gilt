#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::{
    fmt::Write,
    fs,
    path::Path,
    process::{Command, Output},
};

fn build(dir: &Path, reviewed: &str, source: &str) -> Output {
    let input = dir.join("policy.gilt");
    let baseline = dir.join("contracts.json");
    let program = gilt::syntax::parse(reviewed).unwrap();
    fs::write(
        &baseline,
        serde_json::to_vec(&gilt::baseline::snapshot(&program)).unwrap(),
    )
    .unwrap();
    fs::write(&input, source).unwrap();
    Command::new(env!("CARGO_BIN_EXE_gilt"))
        .arg("build")
        .arg(input)
        .arg("--baseline")
        .arg(baseline)
        .args(["--backend", "direct", "--out"])
        .arg(dir.join("app"))
        .output()
        .unwrap()
}

fn run(dir: &Path, input: &str) -> Output {
    let path = dir.join("input");
    fs::write(&path, input).unwrap();
    Command::new(dir.join("app/program"))
        .stdin(fs::File::open(path).unwrap())
        .output()
        .unwrap()
}

fn run_unverified(dir: &Path, source: &str, input: &str) -> Output {
    use std::os::unix::fs::PermissionsExt;

    let mut program = gilt::syntax::parse(source).unwrap();
    gilt::engine::validate(&mut program).unwrap();
    let bytes = gilt::runtime::direct(&program).unwrap();
    fs::create_dir(dir.join("app")).unwrap();
    let binary = dir.join("app/program");
    fs::write(&binary, bytes).unwrap();
    fs::set_permissions(binary, fs::Permissions::from_mode(0o755)).unwrap();
    run(dir, input)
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
