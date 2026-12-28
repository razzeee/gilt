use serde_json::{Value, json};
use std::{fs, process::Command};

fn quality(source: &str, args: &[&str]) -> std::process::Output {
    let file = tempfile::Builder::new().suffix(".gilt").tempfile().unwrap();
    fs::write(file.path(), source).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_gilt"));
    command.arg("contract-quality").arg(file.path());
    command.args(args).output().unwrap()
}

#[test]
fn option_quality_is_independent_of_parameter_names() {
    for parameter in ["z", "None"] {
        let source = format!(
            "fn choose({parameter}: bool) -> Option<bool>
             ensures match result {{ None => false, Some(x) => x }};
             {{ Some(true) }}"
        );
        assert_eq!(gilt::check(&source, false).status, "passed");
        let out = quality(&source, &["--json"]);
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(report["functions"][0]["status"], "exactly-one", "{report}");
    }
}

#[test]
fn answers_ignore_invalid_bodies_and_report_both_gaps() {
    let source = "fn identity(x:u8)->u8 ensures result == x; {false}
        fn mixed(x:bool)->bool ensures x; {missing(x)}";
    let out = quality(source, &["--json"]);
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["functions"][0]["status"], "exactly-one", "{report}");
    let mixed = &report["functions"][1];
    assert_eq!(mixed["status"], "multiple");
    assert_eq!(mixed["inputs"], json!({"x":true}));
    assert_eq!(mixed["no_result"], json!({"x":false}));
    let human = String::from_utf8(quality(source, &[]).stdout).unwrap();
    assert!(human.contains("no safe result for inputs {\"x\":false}"));
}

#[test]
#[ignore = "requires Z3"]
fn withdrawal_answers_depend_only_on_the_contract() {
    for body in ["0", "balance", "balance / 0"] {
        let source = format!(
            "fn debit(balance: u64, amount: u64) -> u64
                requires balance == 100 && amount == 30;
                ensures result <= balance;
                ensures result == 0 || result == balance - amount;
                {{ {body} }}"
        );
        let out = quality(&source, &["--json"]);
        assert!(out.status.success(), "{out:?}");
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        let debit = &report["functions"][0];
        assert_eq!(debit["status"], "multiple");
        assert_eq!(debit["inputs"], json!({"balance":100, "amount":30}));
        let results = &debit["results"];
        assert!(results == &json!([0, 70]) || results == &json!([70, 0]));
        for (i, text) in [
            "balance == 100 && amount == 30",
            "result <= balance",
            "result == 0 || result == balance - amount",
        ]
        .iter()
        .enumerate()
        {
            let clause = &debit["clauses"][i];
            let start = source.find(text).unwrap();
            assert_eq!(clause["start"], start);
            assert_eq!(clause["end"], start + text.len());
        }
    }
}

#[test]
#[ignore = "requires Z3"]
fn exact_debit_has_one_answer_per_input_even_with_a_wrong_body() {
    let source = "fn debit(balance: u64, amount: u64) -> u64
        ensures result == (if amount <= balance { balance - amount } else { balance });
        { 0 }";
    let out = quality(source, &[]);
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.contains("debit: exactly one safe result per admitted input"),
        "{text}"
    );
    assert!(text.contains("bytes ") && text.contains("ensures result =="));
    let out = quality(source, &["--json"]);
    assert!(out.status.success());
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["functions"][0]["status"], "exactly-one");
}

#[test]
#[ignore = "requires Z3"]
fn missing_results_are_distinct_from_empty_domains() {
    let source = "fn empty(x: u8) -> u8 requires x > 0; requires x == 0; { x }
        fn overflow(x: u8) -> u8 ensures result == x + 1; { 0 }
        fn unsafe_answer(x: u8) -> bool ensures result == (1 / x == 1); { false }
        fn guarded(x: u8) -> bool requires x > 0; ensures result == (1 / x == 1); { false }";
    let out = quality(source, &["--json"]);
    assert!(out.status.success(), "{out:?}");
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let findings = &report["functions"];
    assert_eq!(findings[0]["status"], "empty-domain");
    assert_eq!(findings[1]["status"], "no-result");
    assert_eq!(findings[1]["inputs"], json!({"x":255}));
    assert_eq!(findings[2]["status"], "no-result");
    assert_eq!(findings[2]["inputs"], json!({"x":0}));
    assert_eq!(findings[3]["status"], "exactly-one");
    let out = quality(source, &[]);
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("empty: empty input domain"));
    assert!(text.contains("overflow: no safe result for inputs {\"x\":255}"));
}

#[cfg(unix)]
#[test]
fn timeout_during_existence_never_establishes_exactness() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("debit.gilt");
    fs::write(&file, "fn debit(b:u8) -> u8 ensures result == b; { 0 }").unwrap();
    let solver = dir.path().join("solver");
    fs::write(&solver, "#!/bin/sh\ncase \"$(cat)\" in\n*forall*) echo unknown;;\n*distinct*) echo unsat;;\n*) echo sat;;\nesac\n").unwrap();
    fs::set_permissions(&solver, fs::Permissions::from_mode(0o700)).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .arg("contract-quality")
        .arg(file)
        .arg("--json")
        .env("GILT_Z3", solver)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let debit = &report["functions"][0];
    assert_eq!(debit["status"], "incomplete");
    let reason = debit["reason"].as_str().unwrap();
    assert!(
        reason.contains("existence") && reason.contains("timed out"),
        "{reason}"
    );
}

#[cfg(unix)]
#[test]
fn incomplete_queries_and_invalid_witnesses_never_report_a_pair() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("debit.gilt");
    fs::write(
        &file,
        "fn debit(b:u8) -> u8 requires b == 100; ensures result <= b; ensures result != 7; { 0 }",
    )
    .unwrap();
    let solver = dir.path().join("solver");
    for (response, reason) in [
        ("unknown", "unknown"),
        ("((p0 99)(p1 0)(p2 70))", "admitted"),
        ("((p0 100)(p1 0)(p2 0))", "distinct"),
        ("((p0 100)(p1 256)(p2 70))", "domain"),
        ("((p0 100)(p1 101)(p2 70))", "ensures"),
        ("((p0 100)(p1 0)(p2 7))", "ensures"),
    ] {
        let status = if response == "unknown" {
            "unknown"
        } else {
            "sat"
        };
        fs::write(
            &solver,
            format!("#!/bin/sh\necho {status}\nif grep -q get-value; then echo '{response}'; fi\n"),
        )
        .unwrap();
        fs::set_permissions(&solver, fs::Permissions::from_mode(0o700)).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .arg("contract-quality")
            .arg(&file)
            .arg("--json")
            .env("GILT_Z3", &solver)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1));
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(report["status"], "incomplete");
        let debit = &report["functions"][0];
        assert_eq!(debit["status"], "incomplete");
        assert!(
            debit["reason"].as_str().unwrap().contains(reason),
            "{report}"
        );
        assert!(debit.get("results").is_none());
    }
}
