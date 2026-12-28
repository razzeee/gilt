use serde_json::Value;
use std::{fs, process::Command};

fn quality(contract: &str) -> (tempfile::NamedTempFile, Command) {
    let file = tempfile::Builder::new().suffix(".gilt").tempfile().unwrap();
    fs::write(
        file.path(),
        format!("fn debit(balance: u8, amount: u8) -> u8 {contract} {{ amount }}"),
    )
    .unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_gilt"));
    command.arg("contract-quality").arg(file.path());
    (file, command)
}

#[test]
#[ignore = "requires Z3"]
fn strict_rejects_freedom_and_unused_inputs_only_on_request() {
    for (contract, advice) in [
        ("ensures result <= balance || result == amount;", true),
        ("ensures result == balance;", true),
        ("ensures result == balance && amount == amount;", true),
        (
            "requires amount <= balance; ensures result == balance;",
            false,
        ),
    ] {
        let (_file, mut cmd) = quality(contract);
        let out = cmd.output().unwrap();
        assert!(out.status.success(), "{out:?}");
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(
            text.contains("amount: ") && text.contains("result domain: restricted"),
            "{text}"
        );
        assert_eq!(text.contains("advice:"), advice);
        let out = cmd.arg("--strict").output().unwrap();
        assert_eq!(out.status.code(), Some(i32::from(advice)));
        assert_eq!(
            String::from_utf8(out.stdout)
                .unwrap()
                .contains("strict policy failed"),
            advice
        );
        let out = cmd.arg("--json").output().unwrap();
        assert_eq!(out.status.code(), Some(i32::from(advice)));
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(report["status"], if advice { "failed" } else { "complete" });
        assert_eq!(report["strict"], true);
    }
}

#[cfg(unix)]
#[test]
#[ignore = "requires Z3"]
fn unknown_during_influence_never_means_irrelevant() {
    use std::os::unix::fs::PermissionsExt;
    let (_file, mut cmd) = quality("ensures result <= balance && amount == amount;");
    let dir = tempfile::tempdir().unwrap();
    let solver = dir.path().join("solver");
    fs::write(
        &solver,
        r#"#!/bin/sh
query=$(cat)
case "$query" in
    *"() Int q1)"*) echo unknown ;;
    *) echo "$query" | "$REAL_Z3" "$@" ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(&solver, fs::Permissions::from_mode(0o700)).unwrap();
    let out = cmd
        .env(
            "REAL_Z3",
            std::env::var_os("GILT_Z3").unwrap_or_else(|| "z3".into()),
        )
        .env("GILT_Z3", solver)
        .args(["--json", "--strict"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["status"], "incomplete");
    let debit = &report["functions"][0];
    assert!(
        debit["reason"].as_str().unwrap().contains("unknown"),
        "{report}"
    );
    assert!(debit.get("influence").is_none());
}

#[test]
#[ignore = "requires Z3"]
fn unrestricted_requires_every_result_for_every_admitted_input() {
    for (contract, expected) in [
        ("ensures result <= balance;", "restricted"),
        ("ensures result == result;", "unrestricted"),
        (
            "requires balance == 255; ensures result <= balance;",
            "unrestricted",
        ),
        (
            "ensures result == 0 || amount / result == amount / result;",
            "unrestricted",
        ),
        ("ensures amount / result == amount / result;", "restricted"),
    ] {
        let (_file, mut cmd) = quality(contract);
        let out = cmd.arg("--json").output().unwrap();
        assert!(out.status.success(), "{out:?}");
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(report["functions"][0]["status"], "multiple");
        assert_eq!(
            report["functions"][0]["result_domain"], expected,
            "{report}"
        );
    }
}

#[test]
#[ignore = "requires Z3"]
fn vary_one_input_while_holding_the_other_and_result_fixed() {
    for (pre, expected) in [
        ("", "absent"),
        ("requires amount == amount;", "irrelevant"),
        ("requires amount <= balance;", "admission"),
    ] {
        let (_file, mut cmd) = quality(&format!("{pre} ensures result <= balance;"));
        let out = cmd.arg("--json").output().unwrap();
        assert!(out.status.success(), "{out:?}");
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        let inputs = &report["functions"][0]["influence"];
        assert_eq!(inputs["amount"], expected, "{report}");
        assert_eq!(
            inputs["balance"],
            if pre.contains("<=") {
                "both"
            } else {
                "results"
            }
        );
    }
}
