use std::process::{Command, Output};

const SEARCH: &str = r#"
fn initial(state: u8) -> bool { state == 0 }
fn invariant(state: u8) -> bool { state <= 2 }
fn admitted(state: u8, event: bool) -> bool { state != 2 }
fn step(state: u8, event: bool) -> u8 { if event { 1 } else { 0 } }
"#;

fn run(source: &str, flags: &[&str]) -> Output {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("search.gilt");
    std::fs::write(&file, source).unwrap();
    Command::new(env!("CARGO_BIN_EXE_gilt"))
        .arg("induction")
        .arg(file)
        .args(flags)
        .output()
        .unwrap()
}

#[test]
fn induction_replays_signed_temperature_underflow() {
    let source = "fn initial(s: i8) -> bool { s == -128 }
        fn invariant(s: i8) -> bool { s <= 0 }
        fn admitted(s: i8, e: i8) -> bool { e == -1 && s > -128 }
        fn step(s: i8, e: i8) -> i8 { s + e }";
    let output = run(source, &["--json"]);
    assert!(output.status.success(), "{output:?}");
    let report = failure(&source.replace(" && s > -128", ""));
    assert_eq!(report["diagnostic"]["code"], "arithmetic");
    assert_eq!(report["diagnostic"]["counterexample"]["state"], "-128");
    assert_eq!(report["diagnostic"]["counterexample"]["event"], "-1");
}

#[test]
fn induction_checks_u16_states_events_and_helpers() {
    let source = "fn valid(x: uint16) -> bool { x <= 65535 }
        fn initial(s: u16) -> bool { s == 0 }
        fn invariant(s: u16) -> bool { valid(s) }
        fn admitted(s: u16, e: uint16) -> bool { e == 1 && s < 65535 }
        fn step(s: u16, e: u16) -> u16 { s + e }";
    let output = run(source, &["--json"]);
    assert!(output.status.success(), "{output:?}");
    let report = failure(&source.replace(" && s < 65535", ""));
    assert_eq!(report["step"], "failed");
    assert_eq!(report["diagnostic"]["code"], "arithmetic");
    assert_eq!(report["diagnostic"]["counterexample"]["state"], "65535");
    assert_eq!(report["diagnostic"]["counterexample"]["event"], "1");
}

#[test]
fn induction_checks_u32_state_overflow() {
    let source = "fn initial(s: u32) -> bool { s == 0 }
        fn invariant(s: u32) -> bool { s <= 4294967295 }
        fn admitted(s: u32, e: uint32) -> bool { e == 1 && s < 4294967295 }
        fn step(s: u32, e: u32) -> u32 { s + e }";
    let output = run(source, &["--json"]);
    assert!(output.status.success(), "{output:?}");
    let report = failure(&source.replace(" && s < 4294967295", ""));
    assert_eq!(report["diagnostic"]["code"], "arithmetic");
    assert_eq!(
        report["diagnostic"]["counterexample"]["state"],
        "4294967295"
    );
}

#[test]
fn induction_requires_scalar_states_and_events() {
    for source in [
        format!(
            "enum Event {{ Start, Stop }}\n{}",
            SEARCH
                .replace("event: bool", "event: Event")
                .replace("if event { 1 } else { 0 }", "state")
        ),
        "fn initial(s:Option<Option<u8>>)->bool {true}
        fn invariant(s:Option<Option<u8>>)->bool {true}
        fn admitted(s:Option<Option<u8>>,e:bool)->bool {true}
        fn step(s:Option<Option<u8>>,e:bool)->Option<Option<u8>> {s}"
            .into(),
    ] {
        assert_eq!(failure(&source)["diagnostic"]["code"], "induction-policy");
    }
}

#[test]
fn symbolic_induction_allows_a_terminal_state() {
    let output = run(SEARCH, &["--json"]);
    assert!(output.status.success(), "{output:?}");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let evidence = &report["results"][0];
    assert_eq!(evidence["phase"], "symbolic-induction");
    assert_eq!(evidence["state_type"], "u8");
    assert_eq!(evidence["event_type"], "bool");
    assert_eq!(evidence["initial"], "passed");
    assert_eq!(evidence["step"], "passed");
}

fn failure(source: &str) -> serde_json::Value {
    let output = run(source, &["--json"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let mut result = report["results"][0].clone();
    result["diagnostic"] = report["results"][1]["diagnostic"].clone();
    result
}

#[test]
fn distinguishes_a_bad_initial_state_from_an_unreachable_step() {
    let base = failure(&SEARCH.replace("state == 0", "state == 0 || state == 3"));
    assert_eq!(base["initial"], "failed");
    assert_eq!(base["step"], "skipped");
    assert_eq!(base["diagnostic"]["counterexample"]["state"], "3");
    assert_eq!(base["diagnostic"]["code"], "initial-invariant");

    let unreachable = SEARCH.replace("state != 2", "true").replace(
        "if event { 1 } else { 0 }",
        "if state == 2 { 3 } else { 0 }",
    );
    let step = failure(&unreachable);
    assert_eq!(step["initial"], "passed");
    assert_eq!(step["step"], "failed");
    assert_eq!(step["diagnostic"]["counterexample"]["state"], "2");
    assert_eq!(step["diagnostic"]["code"], "step-invariant");
    assert!(
        step["diagnostic"]["message"]
            .as_str()
            .unwrap()
            .contains("unreachable")
    );
}

#[test]
fn empty_domains_fail_in_every_format() {
    for (predicate, code) in [
        ("state == 0", "empty-initial"),
        ("state != 2", "empty-step"),
    ] {
        let source = SEARCH.replace(predicate, "false");
        assert_eq!(failure(&source)["diagnostic"]["code"], code);
        let human = run(&source, &[]);
        assert_eq!(human.status.code(), Some(1));
        assert!(String::from_utf8(human.stdout).unwrap().contains(code));
        let stream = run(&source, &["--jsonl"]);
        assert_eq!(stream.status.code(), Some(1));
        let events: Vec<serde_json::Value> = String::from_utf8(stream.stdout)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(events[1]["result"]["diagnostic"]["code"], code);
        assert_eq!(events[2]["event"], "summary");
        assert_eq!(events[2]["exit"], 1);
    }
}

#[test]
fn transition_must_be_safe_and_defined_only_on_admitted_inputs() {
    let restricted = SEARCH
        .replace("state != 2", "event && state != 2")
        .replace("-> u8 {", "-> u8 requires event; {");
    assert!(run(&restricted, &[]).status.success());
    let partial = failure(&restricted.replace("event && ", ""));
    assert_eq!(partial["diagnostic"]["code"], "precondition");
    assert_eq!(partial["diagnostic"]["counterexample"]["event"], false);
    for (before, after) in [
        ("if event { 1 } else { 0 }", "(state + 255) - 255"),
        ("state != 2", "1 / state > 0"),
    ] {
        let unsafe_policy = failure(&SEARCH.replace(before, after));
        assert_eq!(unsafe_policy["step"], "failed");
        assert_eq!(unsafe_policy["diagnostic"]["code"], "arithmetic");
    }
}

#[test]
fn rejects_mismatched_event_types_before_proof() {
    let report = failure(&SEARCH.replacen("event: bool", "event: u8", 1));
    assert_eq!(report["diagnostic"]["code"], "induction-policy");
    assert_eq!(report["initial"], "skipped");
    assert_eq!(report["step"], "skipped");
}

#[cfg(unix)]
#[test]
fn unknown_is_incomplete_without_a_counterexample() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let solver = dir.path().join("solver");
    std::fs::write(&solver, "#!/bin/sh\ncat >/dev/null\necho unknown\n").unwrap();
    std::fs::set_permissions(&solver, std::fs::Permissions::from_mode(0o700)).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .env("GILT_Z3", solver)
        .args(["induction", "examples/search-induction.gilt", "--json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(3));
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let diagnostic = &report["results"][1]["diagnostic"];
    assert!(diagnostic["message"].as_str().unwrap().contains("unknown"));
    assert!(diagnostic["counterexample"].is_null());
}

#[test]
fn search_example_covers_the_full_event_type_and_reports_incomplete_proofs() {
    let file = "examples/search-induction.gilt";
    let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .args(["induction", file, "--jsonl"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    let summary: serde_json::Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
    assert_eq!(summary["exit"], 0);
    let broken = std::fs::read_to_string(file)
        .unwrap()
        .replace("if (event == 0)", "if (event == 18446744073709551615)")
        .replace("{ 1 }", "{ 3 }");
    let failure = failure(&broken);
    assert_eq!(
        failure["diagnostic"]["counterexample"]["event"],
        "18446744073709551615"
    );

    let missing = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .env("GILT_Z3", missing.path().join("missing"))
        .args(["induction", file, "--json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(3));
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["status"], "incomplete");
    assert_eq!(report["results"][0]["initial"], "incomplete");
    assert_eq!(report["results"][0]["step"], "skipped");
}
