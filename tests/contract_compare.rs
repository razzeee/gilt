use serde_json::Value;
use std::{fs, process::Command};

fn compare(old: &str, new: &str, success: bool) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_gilt"));
    command.arg("contract-compare");
    for (file, source) in [("old.gilt", old), ("new.gilt", new)] {
        let path = dir.path().join(file);
        fs::write(&path, source).unwrap();
        command.arg(path);
    }
    command.args(["--function", "debit"]);
    let human = command.output().unwrap();
    let out = command.arg("--json").output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(if success { 0 } else { 1 }),
        "{out:?}"
    );
    assert_eq!(human.status, out.status);
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let text = String::from_utf8(human.stdout).unwrap();
    if let Some(revision) = report["revision"]
        .as_str()
        .filter(|_| report["diagnostic"].is_object())
    {
        assert!(text.contains(&format!("{revision}.gilt:2:")), "{text}");
    }
    let expected = match report["status"].as_str().unwrap() {
        "lost-input" => "lost input",
        "new-result" => "newly permitted result",
        "invalid-contract" => report["reason"].as_str().unwrap(),
        status => status,
    };
    assert!(text.contains(expected), "{text}");
    report
}

#[test]
fn malformed_revision_keeps_the_expression_and_source() {
    let valid = "fn debit(x:u8)->u8 {x}";
    let bad = "\nfn debit(x:u8)->u8 {false}";
    for (old, new, revision) in [(valid, bad, "new"), (bad, valid, "old")] {
        let report = compare(old, new, false);
        assert_eq!(report["revision"], revision);
        assert_eq!(report["diagnostic"]["start"], bad.find("false").unwrap());
    }
}

#[test]
fn changed_signature_requires_review() {
    let old = "fn debit(balance:u8) -> u8 { balance }";
    let report = compare(old, &old.replace("u8", "u64"), false);
    assert_eq!(report["status"], "incomplete");
    assert!(report["reason"].as_str().unwrap().contains("signature"));
}

#[cfg(unix)]
#[test]
fn unknown_is_inconclusive_even_for_identical_sources() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("old.gilt");
    fs::write(&source, "fn debit(x:u8) -> u8 { x }").unwrap();
    let solver = dir.path().join("solver");
    fs::write(&solver, "#!/bin/sh\ncat >/dev/null\necho unknown\n").unwrap();
    fs::set_permissions(&solver, fs::Permissions::from_mode(0o700)).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .arg("contract-compare")
        .arg(&source)
        .arg(&source)
        .args(["--function", "debit", "--json"])
        .env("GILT_Z3", solver)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["status"], "incomplete");
    assert!(report["reason"].as_str().unwrap().contains("unknown"));
}

#[test]
#[ignore = "requires Z3"]
fn helper_changes_are_resolved_in_each_revision() {
    let old = "fn allowed(x:u8) -> bool { x == 70 }
        fn debit(balance:u8) -> u8 requires balance == 100; ensures allowed(result); { 70 }";
    let new = old.replace("x == 70", "x == 70 || x == 0");
    let report = compare(old, &new, false);
    assert_eq!(report["status"], "new-result", "{report}");
    assert_eq!(report["inputs"]["balance"], 100);
    assert_eq!(report["result"], 0);
}

#[test]
#[ignore = "requires Z3"]
fn zero_withdrawal_can_be_added_but_not_removed() {
    let all = "fn debit(balance:u64, amount:u64) -> u64
        ensures result == (if amount <= balance { balance - amount } else { balance }); { 0 }";
    let positive = all.replace("ensures", "requires amount > 0; ensures");
    let lost = compare(all, &positive, false);
    assert_eq!(lost["status"], "lost-input");
    assert_eq!(lost["inputs"]["amount"], 0);
    assert_eq!(compare(&positive, all, true)["status"], "compatible");
}

#[test]
#[ignore = "requires Z3"]
fn partial_guarantees_can_narrow_the_set_of_balances() {
    let weak = "fn debit(balance:u64, amount:u64) -> u64
        requires balance == 100 && amount == 30;
        ensures result <= balance; { 0 }";
    let strong = weak.replace("{ 0 }", "ensures result >= balance - amount; { 0 }");
    let wrong = compare(&strong, weak, false);
    assert_eq!(wrong["status"], "new-result");
    assert_eq!(wrong["inputs"]["balance"], 100);
    assert_eq!(wrong["inputs"]["amount"], 30);
    assert!(wrong["result"].as_u64().unwrap() < 70);
    assert_eq!(compare(weak, &strong, true)["status"], "compatible");
    let rewrite = strong.replace("result <= balance", "balance >= result");
    assert_eq!(compare(&strong, &rewrite, true)["status"], "equivalent");
}

#[test]
#[ignore = "requires Z3"]
fn each_side_needs_safe_clauses_and_an_answer_for_every_admitted_input() {
    let valid = "fn debit(x:u8) -> u8 { x }";
    for (clause, reason) in [
        ("requires 1 / x == 0;", "unsafe requires"),
        ("ensures result == 0 || 1 / x == 0;", "unsafe ensures"),
        ("requires x != x;", "empty domain"),
        ("ensures x != 7;", "no result"),
    ] {
        let invalid = valid.replace("{ x }", &format!("{clause} {{ x }}"));
        for (old, new, side) in [
            (valid, invalid.as_str(), "new"),
            (invalid.as_str(), valid, "old"),
        ] {
            let report = compare(old, new, false);
            assert_eq!(report["status"], "invalid-contract", "{report}");
            assert_eq!(report["revision"], side);
            assert_eq!(report["reason"], reason);
            if reason == "no result" {
                assert_eq!(report["inputs"]["x"], 7);
            }
        }
    }
}
