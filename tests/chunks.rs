use gilt::{
    baseline, chunks, engine,
    symbolic::{self, Verifier},
    syntax,
};

fn protected(source: &str) -> String {
    serde_json::to_string(&baseline::snapshot(&syntax::parse(source).unwrap())).unwrap()
}

fn replace(source: &str, function: &str, body: &str) -> String {
    let p = syntax::parse(source).unwrap();
    let f = p.functions.iter().find(|f| f.name == function).unwrap();
    let mut result = source.to_string();
    result.replace_range(f.body.start..f.body.end, body);
    result
}

#[test]
fn chunks_reject_scope_contract_and_test_edits_before_proving() {
    let base = "fn f(x: u8) -> u8 ensures result == x; { x } fn g(x: u8) -> u8 ensures result == x; { x } test t { f(1) == 1 }";
    let baseline = protected(base);
    for candidate in [
        base.to_string(),
        base.replace("{ x }", "{ x + 0 }"),
        base.replace("result == x", "true"),
        base.replace("test t { f(1) == 1 }", ""),
    ] {
        let (report, chunk) =
            chunks::create(base, &candidate, &baseline, &mut Verifier::new("/missing"));
        assert_eq!(report.status, "failed");
        assert!(chunk.is_none());
        assert!(report.proofs.is_empty());
    }
}

#[test]
fn atomic_publication_preserves_existing_files() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("file");
    chunks::publish(&path, b"complete").unwrap();
    assert!(chunks::publish(&path, b"replacement").is_err());
    assert_eq!(std::fs::read(path).unwrap(), b"complete");
}

#[test]
#[ignore = "requires Z3; CI runs with --include-ignored"]
fn independent_chunks_merge_and_conflicting_or_stale_chunks_do_not() {
    let base = include_str!("../examples/transfer.gilt");
    let protected = include_str!("../examples/transfer.contracts.json");
    let debit = replace(
        base,
        "debit",
        "if !can_transfer(sender, recipient, amount, authorized) { sender } else { sender - amount }",
    );
    let credit = replace(
        base,
        "credit",
        "if !can_transfer(sender, recipient, amount, authorized) { recipient } else { recipient + amount }",
    );
    let mut verifier = Verifier::new(&symbolic::solver_path());
    let (a_report, a) = chunks::create(base, &debit, protected, &mut verifier);
    assert_eq!(a_report.status, "passed");
    assert_eq!(a_report.impacted_functions, ["debit", "transfer_laws"]);
    let (_, b) = chunks::create(base, &credit, protected, &mut verifier);
    let (a, b) = (a.unwrap(), b.unwrap());
    let (report, merged) = chunks::merge(base, &[a.clone(), b.clone()], protected, &mut verifier);
    assert_eq!(report.status, "passed", "{:?}", report.diagnostics);
    assert_eq!(report.applied_functions, ["credit", "debit"]);
    let merged = merged.unwrap();
    assert!(merged.contains("if !(can_transfer"));
    let (_, reversed) = chunks::merge(base, &[b, a.clone()], protected, &mut verifier);
    assert_eq!(Some(merged), reversed);
    let (stale, _) = chunks::merge(
        &format!("{base}\n"),
        std::slice::from_ref(&a),
        protected,
        &mut verifier,
    );
    assert_eq!(stale.diagnostics[0].code, "chunk-stale");
    let mut forged = a.clone();
    forged.after_body_sha256 = "forged".into();
    let (bad, _) = chunks::merge(base, &[forged], protected, &mut verifier);
    assert_eq!(bad.diagnostics[0].code, "chunk-integrity");
    // Even a self-consistent artifact is untrusted: re-prove its candidate.
    let mut self_consistent = a.clone();
    self_consistent.candidate_source = replace(base, "debit", "0");
    self_consistent.candidate_sha256 = baseline::hash(&self_consistent.candidate_source);
    self_consistent.after_body_sha256 = baseline::hash("0");
    let (rejected, source) = chunks::merge(base, &[self_consistent], protected, &mut verifier);
    assert_eq!(rejected.status, "failed");
    assert!(source.is_none());
    assert!(
        rejected
            .proofs
            .last()
            .unwrap()
            .functions
            .iter()
            .any(|f| f.counterexample_replayed)
    );
    let alternate = replace(
        base,
        "debit",
        "if can_transfer(sender, recipient, amount, authorized) { (sender - amount) + 0 } else { sender }",
    );
    let (_, c) = chunks::create(base, &alternate, protected, &mut verifier);
    let (conflict, _) = chunks::merge(base, &[a, c.unwrap()], protected, &mut verifier);
    assert_eq!(conflict.diagnostics[0].code, "chunk-conflict");
}

#[test]
#[ignore = "requires Z3; CI runs with --include-ignored"]
fn individually_valid_chunks_can_fail_the_combined_global_invariant() {
    let base = "fn left() -> u8 ensures result <= 1; { 0 } fn right() -> u8 ensures result <= 1; { 0 } fn invariant() -> bool ensures result; { left() + right() <= 1 }";
    let protected = protected(base);
    let mut verifier = Verifier::new(&symbolic::solver_path());
    let (a_report, a) =
        chunks::create(base, &replace(base, "left", "1"), &protected, &mut verifier);
    let (b_report, b) = chunks::create(
        base,
        &replace(base, "right", "1"),
        &protected,
        &mut verifier,
    );
    assert_eq!(a_report.status, "passed");
    assert_eq!(b_report.status, "passed");
    let (report, merged) =
        chunks::merge(base, &[a.unwrap(), b.unwrap()], &protected, &mut verifier);
    assert_eq!(report.status, "failed");
    assert!(merged.is_none());
    assert!(
        report
            .proofs
            .last()
            .unwrap()
            .diagnostics
            .iter()
            .any(|d| d.code == "postcondition")
    );
}

#[test]
#[ignore = "requires Z3; CI runs with --include-ignored"]
fn cached_proofs_invalidate_transitive_changes_and_always_execute_tests() {
    let base = "fn f(x: u8) -> u8 ensures result == x; { x } fn g(x: u8) -> u8 ensures result == x; { f(x) } test t { g(1) == 1 }";
    let mut verifier = Verifier::new(&symbolic::solver_path());
    let initial = verifier.prove(base, None);
    assert_eq!(initial.report.solver_queries, 4);
    let repeated = verifier.prove(base, None);
    assert_eq!(repeated.report.solver_queries, 0);
    assert_eq!(repeated.report.cache_hits, 4);
    let test_changed = verifier.prove(
        &base.replace("test t { g(1) == 1 }", "test t { false }"),
        None,
    );
    assert_eq!(test_changed.report.cache_hits, 4);
    assert_eq!(test_changed.report.status, "failed");
    let broken = verifier.prove(&replace(base, "f", "0"), None);
    assert_eq!(broken.report.status, "failed");
    assert!(
        broken
            .report
            .functions
            .iter()
            .all(|f| f.counterexample_replayed)
    );
    assert_eq!(broken.report.cache_hits, 2);
    for name in ["f", "g"] {
        let admission = format!("{name}.reachable.smt2");
        let violation = format!("{name}.violation.smt2");
        assert_eq!(initial.queries[&admission], broken.queries[&admission]);
        assert_ne!(initial.queries[&violation], broken.queries[&violation]);
    }
}

#[test]
#[ignore = "requires Z3"]
fn admission_depends_on_concrete_precondition_helpers() {
    let source = "fn allowed(x:u8) -> bool { x == 1 } fn value(x:u8) -> u8 requires allowed(x); ensures result == x; { x }";
    let mut verifier = Verifier::new(&symbolic::solver_path());
    let base = verifier.prove(source, None);
    assert_eq!(base.report.status, "passed");
    let edited = verifier.prove(&source.replace("{ x }", "{ x + 0 }"), None);
    assert_eq!(edited.report.status, "passed");
    assert_eq!(edited.report.cache_hits, 3);
    assert_eq!(edited.report.solver_queries, 1);
    let empty = verifier.prove(&source.replace("x == 1", "x < 0"), None);
    assert_eq!(empty.report.status, "failed");
    assert_eq!(empty.report.functions[1].non_vacuity, "unsat");
    assert_ne!(
        base.queries["value.reachable.smt2"],
        empty.queries["value.reachable.smt2"]
    );
}

#[test]
#[ignore = "requires Z3; CI runs with --include-ignored"]
fn recovery_model_proves_idempotence_and_rejects_double_apply() {
    let source = include_str!("../examples/recovery.gilt");
    let mut verifier = Verifier::new(&symbolic::solver_path());
    let protected = Some(include_str!("../examples/recovery.contracts.json"));
    let good = verifier.prove(source, protected);
    assert_eq!(
        good.report.status, "passed",
        "{:?}",
        good.report.diagnostics
    );
    assert_eq!(good.report.functions.len(), 6);
    assert_eq!(good.report.tests_passed, 6);
    let broken = replace(
        source,
        "recover_recipient",
        "if committed { observed + amount } else { recipient }",
    );
    let bad = verifier.prove(&broken, protected);
    assert_eq!(bad.report.status, "failed");
    assert!(
        bad.report
            .functions
            .iter()
            .any(|f| f.counterexample_replayed)
    );
    let inverted = replace(
        source,
        "recover_sender",
        "if !committed { debit(sender, recipient, amount, authorized) } else { sender }",
    );
    assert_eq!(verifier.prove(&inverted, protected).report.status, "failed");
}

#[test]
#[ignore = "requires Z3; CI runs with --include-ignored"]
fn workflow_benchmark_reproduces_detection_and_cache_savings() {
    let report = gilt::workflow::benchmark(
        std::path::Path::new("benchmarks/changes.gilt.json"),
        1,
        &symbolic::solver_path(),
    )
    .unwrap();
    let summaries = report["summaries"].as_array().unwrap();
    assert_eq!(summaries[0]["missed_regressions"], 3);
    assert_eq!(summaries[1]["missed_regressions"], 0);
    assert_eq!(summaries[2]["missed_regressions"], 0);
    assert!(
        summaries[2]["solver_queries"].as_u64().unwrap()
            < summaries[1]["solver_queries"].as_u64().unwrap()
    );
    for summary in summaries {
        assert_eq!(summary["false_rejections"], 0);
    }
}

#[test]
fn impact_analysis_includes_contract_dependencies() {
    let source = "fn f() -> u8 { 0 } fn g() -> u8 ensures f() == 0; { 0 } fn h() -> u8 { g() }";
    let mut p = syntax::parse(source).unwrap();
    engine::validate(&mut p).unwrap();
    assert_eq!(chunks::impacted(&p, &["f".into()]), ["f", "g", "h"]);
}
