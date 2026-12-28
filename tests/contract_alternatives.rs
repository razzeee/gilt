use serde_json::{Value, json};
use std::{fs, process::Command};

const EXACT: &str = "result == (if amount <= balance { balance - amount } else { balance })";

#[test]
fn alternatives_locate_the_original_clause_and_invalid_examples() {
    let (dir, mut cmd) = review(EXACT);
    let source = format!("\n\nfn debit(balance:u64,amount:u64)->u64\n ensures {EXACT}; {{0}}");
    fs::write(dir.path().join("review.gilt"), &source).unwrap();
    let text = String::from_utf8(cmd.output().unwrap().stdout).unwrap();
    assert!(text.contains("review.gilt:4:"), "{text}");
    for input in [
        "\ntest invalid {debit(true,0) == 1}",
        "\nrecord Bad {x:u8} test invalid {true}",
    ] {
        fs::write(dir.path().join("examples.gilt"), input).unwrap();
        let output = cmd.output().unwrap();
        assert!(!output.status.success());
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains("examples.gilt:2:"), "{text}");
    }
}

#[test]
fn partial_contract_and_examples_allow_the_exception() {
    let (_dir, mut command) = review("result <= balance");
    let output = command.output().unwrap();
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert_eq!(text.matches("contract: passed").count(), 3);
    assert!(text.contains("Survivors: [\"amount-7\"]"));
    assert!(text.contains("completeness"));
}

#[test]
fn missing_solver_leaves_proofs_incomplete_but_examples_still_run() {
    let (dir, mut command) = review(EXACT);
    let output = command
        .env("GILT_Z3", dir.path().join("missing"))
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["status"], "incomplete");
    assert_eq!(report["attempts"][0]["examples"], "rejected");
    assert_eq!(report["attempts"][2]["examples"], "passed");
    for attempt in report["attempts"].as_array().unwrap() {
        assert_eq!(attempt["contract"], "incomplete");
        assert_eq!(attempt["diagnostics"][0]["code"], "solver");
    }
}

#[test]
fn inadmissible_example_does_not_discard_proofs_or_other_examples() {
    let (dir, mut command) = review("result <= balance");
    fs::write(dir.path().join("review.gilt"),
        "fn debit(balance: u64, amount: u64) -> u64 requires amount <= balance; ensures result <= balance; { balance }").unwrap();
    let output = command.arg("--json").output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["status"], "incomplete");
    assert_eq!(report["attempts"][0]["rejected_by"], json!(["partial"]));
    assert_eq!(report["survivors"], json!([]));
    for attempt in report["attempts"].as_array().unwrap() {
        assert_eq!(attempt["contract"], "passed");
        assert_eq!(attempt["examples"], "incomplete");
        assert_eq!(
            attempt["example_errors"]["insufficient"]["code"],
            "precondition"
        );
    }
}

fn review(condition: &str) -> (tempfile::TempDir, Command) {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("review.gilt"),
        format!("fn debit(balance: u64, amount: u64) -> u64 ensures {condition}; {{ 0 }}"),
    )
    .unwrap();
    fs::write(
        dir.path().join("examples.gilt"),
        "test partial { debit(100, 30) == 70 }
         test full { debit(100, 100) == 0 }
         test insufficient { debit(100, 101) == 100 }",
    )
    .unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_gilt"));
    command.current_dir(dir.path()).args([
        "contract-alternatives",
        "review.gilt",
        "--examples",
        "examples.gilt",
    ]);
    (dir, command)
}

#[test]
fn exact_contract_catches_the_exception_that_examples_miss() {
    let (dir, mut command) = review(EXACT);
    let inputs =
        || ["review.gilt", "examples.gilt"].map(|file| fs::read(dir.path().join(file)).unwrap());
    let before = inputs();
    let output = command.arg("--json").output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(before, inputs());
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["budget"], 3);
    let attempts = &report["attempts"];
    for (index, (name, rejected)) in [
        ("zero", json!(["partial", "insufficient"])),
        ("unchanged", json!(["partial", "full"])),
        ("amount-7", json!([])),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(attempts[index]["name"], name);
        assert_eq!(attempts[index]["contract"], "rejected");
        assert_eq!(attempts[index]["rejected_by"], rejected);
    }
    assert_eq!(attempts[2]["diagnostics"][0]["counterexample"]["amount"], 7);
    assert_eq!(attempts[2]["examples"], "passed");
    assert_eq!(report["survivors"], json!([]));
    assert!(report["limit"].as_str().unwrap().contains("completeness"));
}
