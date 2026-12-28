use gilt::{
    baseline,
    symbolic::{Verifier, solver_path},
    syntax,
};
use std::{fs, process::Command};

const SOURCE: &str = include_str!("../examples/eligibility.gilt");

#[test]
fn protected_calls_report_binding_type_and_resolution_errors_at_use() {
    let trusted =
        serde_json::to_string(&baseline::pinned_snapshot(&syntax::parse(SOURCE).unwrap()).unwrap())
            .unwrap();
    for (before, after, call) in [
        (
            "eligible(sender, recipient",
            "eligible(recipient, sender",
            "eligible(recipient, sender, amount, authorized)",
        ),
        (
            "fn positive(amount: u64)",
            "fn positive(amount: u8)",
            "amount",
        ),
        ("fn positive", "fn different", "positive(amount)"),
        ("amount > 0", "funded(amount, amount)", "positive(amount)"),
        (
            "amount > 0",
            "amount > 0 && positive(amount)",
            "positive(amount)",
        ),
    ] {
        let candidate = SOURCE.replacen(before, after, 1);
        let error = baseline::compare(&syntax::parse(&candidate).unwrap(), &trusted).unwrap_err();
        assert!(
            candidate[error.start..error.end].contains(call),
            "{error:?}"
        );
    }
}

#[test]
fn a_decreasing_self_call_is_still_a_cycle_in_a_reviewed_definition() {
    let source = "fn rule(n: u8) -> bool decreases n; { if n == 0 { true } else { rule(n - 1) } } fn policy(n: u8) -> bool requires rule(n); { true }";
    let error = baseline::pinned_snapshot(&syntax::parse(source).unwrap()).unwrap_err();
    assert_eq!(&source[error.start..error.end], "rule(n - 1)");
}

#[test]
fn replacing_a_helper_with_an_existing_equivalent_definition_needs_review() {
    let source = format!("{SOURCE}\nfn other(amount: u64) -> bool {{ amount > 0 }}");
    let trusted = serde_json::to_string(
        &baseline::pinned_snapshot(&syntax::parse(&source).unwrap()).unwrap(),
    )
    .unwrap();
    let candidate = source.replace("positive(amount)", "other(amount)");
    let error = baseline::compare(&syntax::parse(&candidate).unwrap(), &trusted).unwrap_err();
    assert_eq!(&candidate[error.start..error.end], "funded(sender, amount)");
}

#[test]
fn constructors_resolve_before_pinning_calls() {
    let source = "fn wrap(x: u8) -> Option<u8> { Some(x) } fn use_wrap(x: u8) -> bool ensures match wrap(x) { None => false, Some(y) => y == x }; { true }";
    let pinned = baseline::pinned_snapshot(&syntax::parse(source).unwrap()).unwrap();
    assert_eq!(pinned.definitions.unwrap().len(), 1);
}

#[test]
#[ignore = "requires Z3"]
fn unauthorized_transfer_fails_even_when_both_bodies_follow_the_faulty_rule() {
    let faulty = SOURCE.replace("authorized &&", "true &&");
    let report = Verifier::new(&solver_path()).prove(&faulty, None).report;
    assert_eq!(report.status, "failed");
    let error = &report.diagnostics[0];
    assert_eq!(error.code, "postcondition");
    assert!(faulty[error.start..error.end].contains("authorized ||"));
    assert!(error.counterexample.is_some());
}

#[test]
#[ignore = "requires Z3"]
fn reviewed_contracts_pin_the_shared_predicate_and_its_helpers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("review.json");
    let run = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .args([
            "baseline",
            "examples/eligibility.gilt",
            "--pin-dependencies",
            "--out",
        ])
        .arg(&path)
        .output()
        .unwrap();
    assert!(run.status.success(), "{run:?}");
    let trusted = fs::read_to_string(path).unwrap();
    let mut verifier = Verifier::new(&solver_path());
    for (before, after, call) in [
        ("amount > 0", "amount >= 0", "positive(amount)"),
        (
            "amount <= sender",
            "amount < sender",
            "funded(sender, amount)",
        ),
        (
            "authorized &&",
            "true &&",
            "eligible(sender, recipient, amount, authorized)",
        ),
    ] {
        let candidate = SOURCE.replace(before, after);
        let report = verifier.prove(&candidate, Some(&trusted)).report;
        assert_eq!(report.status, "failed");
        let error = &report.diagnostics[0];
        assert_eq!(error.code, "dependency-changed");
        assert_eq!(&candidate[error.start..error.end], call);
    }
    let repair = SOURCE.replace("\n    if eligible", "\n    if authorized && eligible");
    assert_eq!(
        verifier.prove(&repair, Some(&trusted)).report.status,
        "passed"
    );
}
