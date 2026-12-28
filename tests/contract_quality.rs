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
fn exact_debit_excludes_a_second_answer_even_with_a_wrong_body() {
    let source = "fn debit(balance: u64, amount: u64) -> u64
        ensures result == (if amount <= balance { balance - amount } else { balance });
        { 0 }";
    let out = quality(source, &[]);
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("debit: no pair of distinct results; existence unchecked"));
    assert!(text.contains("bytes ") && text.contains("ensures result =="));
    let out = quality(source, &["--json"]);
    assert!(out.status.success());
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["functions"][0]["status"], "no-pair");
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
