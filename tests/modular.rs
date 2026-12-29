use gilt::{
    baseline, chunks,
    symbolic::{self, Verifier},
    syntax,
};

fn modular(source: &str) -> symbolic::ProofRun {
    Verifier::modular(&symbolic::solver_path()).prove(source, None)
}

#[test]
#[ignore = "requires Z3; CI runs with --include-ignored"]
fn transfer_and_recovery_prove_using_published_contracts() {
    for source in [
        include_str!("../examples/transfer.proof"),
        include_str!("../examples/recovery.proof"),
    ] {
        let run = modular(source);
        assert_eq!(run.report.status, "passed", "{:?}", run.report.diagnostics);
        assert!(run.report.functions.iter().all(|f| f.status == "verified"));
        assert_eq!(run.report.proof_mode, symbolic::ProofMode::Modular);
    }
}

#[test]
#[ignore = "requires Z3; CI runs with --include-ignored"]
fn dependencies_are_checked_before_forward_declared_callers() {
    let run = modular(
        "fn caller(x: u8) -> u8 ensures result == x; { leaf(x) } fn leaf(x: u8) -> u8 ensures result == x; { x }",
    );
    assert_eq!(run.report.status, "passed", "{:?}", run.report.diagnostics);
    assert_eq!(run.report.functions[0].name, "leaf");
    assert_eq!(run.report.functions[1].dependencies, ["leaf"]);
}

#[test]
#[ignore = "requires Z3; CI runs with --include-ignored"]
fn weak_contracts_are_distinguished_from_real_bugs() {
    let source = "fn left() -> u8 ensures result <= 1; { 0 } fn right() -> u8 ensures result <= 1; { 0 } fn invariant() -> bool ensures result; { left() + right() <= 1 }";
    assert_eq!(
        symbolic::prove(source, None, &symbolic::solver_path())
            .report
            .status,
        "passed"
    );
    let run = modular(source);
    assert_eq!(run.report.status, "failed");
    assert_eq!(run.report.diagnostics[0].code, "contract-insufficient");
    let invariant = run.report.functions.last().unwrap();
    assert_eq!(invariant.counterexample_query, "sat");
    assert_eq!(
        invariant.concrete_counterexample_query.as_deref(),
        Some("unsat")
    );
    assert!(!invariant.counterexample_replayed);
    let stronger = source.replace("result <= 1", "result == 0");
    assert_eq!(modular(&stronger).report.status, "passed");
    let broken = source.replace("{ 0 }", "{ 1 }");
    let run = modular(&broken);
    assert!(run.report.functions.last().unwrap().counterexample_replayed);
    assert!(
        run.report
            .diagnostics
            .iter()
            .any(|d| d.code == "postcondition")
    );
}

#[test]
#[ignore = "requires Z3; CI runs with --include-ignored"]
fn false_or_invalid_callee_contracts_never_become_axioms() {
    for source in [
        "fn caller() -> bool ensures false; { bad() } fn bad() -> bool ensures false; { true }",
        "fn caller() -> u8 { bad() } fn bad() -> u8 requires false; { 0 }",
        "fn caller(x: u8) -> u8 { bad(x) } fn bad(x: u8) -> u8 ensures result == x; { x + 1 }",
    ] {
        let run = modular(source);
        assert_eq!(run.report.status, "failed");
        assert_eq!(run.report.functions.last().unwrap().status, "blocked");
        assert!(
            run.report
                .diagnostics
                .iter()
                .any(|d| d.code == "dependency-unverified")
        );
    }
}

#[test]
#[ignore = "requires Z3; CI runs with --include-ignored"]
fn call_preconditions_are_obligations_even_when_postconditions_would_hide_failure() {
    let source = "fn inc(x: u8) -> u8 requires x < 255; ensures result == x + 1; { x + 1 } fn caller(x: u8) -> u8 ensures result > x; { inc(x) }";
    let run = modular(source);
    assert_eq!(run.report.status, "failed");
    assert!(
        run.report
            .diagnostics
            .iter()
            .any(|d| d.code == "precondition")
    );
    assert!(run.report.functions.last().unwrap().counterexample_replayed);
    let guarded = source.replace(
        "fn caller(x: u8) -> u8",
        "fn caller(x: u8) -> u8 requires x < 255;",
    );
    assert_eq!(modular(&guarded).report.status, "passed");
}

#[test]
#[ignore = "requires Z3; CI runs with --include-ignored"]
fn unreachable_invalid_calls_do_not_introduce_inconsistent_assumptions() {
    let source = "fn inc(x: u8) -> u8 requires x < 255; ensures result == x + 1; { x + 1 } fn good() -> u8 ensures result == 0; { if false { inc(255) } else { 0 } }";
    assert_eq!(modular(source).report.status, "passed");
    let bad = source.replace(
        "fn good() -> u8 ensures result == 0",
        "fn good() -> u8 ensures result == 1",
    );
    let run = modular(&bad);
    assert_eq!(run.report.status, "failed");
    assert!(run.report.functions.last().unwrap().counterexample_replayed);
}

#[test]
#[ignore = "requires Z3; CI runs with --include-ignored"]
fn concrete_non_vacuity_is_not_replaced_by_abstract_witnesses() {
    let source = "fn pick() -> u8 ensures result <= 1; { 1 } fn impossible() -> u8 requires pick() == 0; ensures result == 0; { 0 }";
    let run = modular(source);
    assert_eq!(run.report.status, "failed");
    assert!(
        run.report
            .diagnostics
            .iter()
            .any(|d| d.code == "vacuous-contract")
    );
    assert_eq!(run.report.functions.last().unwrap().non_vacuity, "unsat");
}

#[test]
#[ignore = "requires Z3; CI runs with --include-ignored"]
fn identical_calls_remain_deterministic_even_with_weak_contracts() {
    let source = "fn pick(x: u64) -> u64 ensures true; { x } fn same(x: u64) -> bool ensures result; { pick(x) == pick(x) }";
    assert_eq!(modular(source).report.status, "passed");
}

#[test]
#[ignore = "requires Z3"]
fn unrelated_function_preserves_lexer_queries() {
    let mut verifier = Verifier::modular(&symbolic::solver_path());
    let source = include_str!("../bootstrap/lexer.proof");
    let original = verifier.prove(source, None);
    let extended = format!("{source}fn extra(x: u8) -> u8 ensures result == x; {{ x }}");
    let next = verifier.prove(&extended, None);
    assert_eq!(next.report.status, "passed");
    assert_eq!(next.report.cache_hits, 8);
    assert_eq!(original.queries.len(), 8);
    for (name, query) in original.queries {
        assert_eq!(next.queries[&name], query);
    }
    let broken = verifier.prove(&extended.replace("byte < 58", "byte < 57"), None);
    assert!(
        broken
            .report
            .functions
            .iter()
            .any(|f| f.name == "identifier_continue" && f.status == "blocked")
    );
}

#[test]
#[ignore = "requires Z3; CI runs with --include-ignored"]
fn modular_cache_reuses_callers_but_never_reuses_dependency_trust() {
    let source = "fn leaf(x: u64) -> u64 ensures result == x; { x } fn caller(x: u64) -> u64 ensures result == x; { leaf(x) }";
    let mut verifier = Verifier::modular(&symbolic::solver_path());
    let initial = verifier.prove(source, None);
    assert_eq!(initial.report.status, "passed");
    let refactored = source.replacen("{ x }", "{ x + 0 }", 1);
    let next = verifier.prove(&refactored, None);
    assert_eq!(next.report.status, "passed");
    assert_eq!(next.report.solver_queries, 1);
    assert_eq!(next.report.cache_hits, 3);
    assert_eq!(
        initial.queries["caller.violation.smt2"],
        next.queries["caller.violation.smt2"]
    );
    let broken = source.replacen("{ x }", "{ 0 }", 1);
    let rejected = verifier.prove(&broken, None);
    assert_eq!(rejected.report.status, "failed");
    assert_eq!(rejected.report.functions.last().unwrap().status, "blocked");
}

#[test]
#[ignore = "requires Z3; CI runs with --include-ignored"]
fn modular_integer_edits_reclassify_cached_caller_failures() {
    let original = "fn value()->i16 ensures true; { 7 }
        fn read()->i32 { convert<i32>(convert<i16>(value())) }";
    let protected =
        serde_json::to_string(&baseline::snapshot(&syntax::parse(original).unwrap())).unwrap();
    let solver = symbolic::solver_path();
    let mut session = Verifier::modular(&solver);
    let mut check = |source: &str, status, code: Option<&str>| {
        let run = session.prove(source, Some(&protected));
        let fresh = Verifier::modular(&solver).prove(source, Some(&protected));
        let report = &run.report;
        assert_eq!(report.status, status, "{report:?}");
        assert_eq!(report.source_sha256, baseline::hash(source));
        assert_eq!(report.diagnostics.first().map(|d| d.code.as_str()), code);
        assert_eq!(run.queries, fresh.queries);
        let evidence = |report: &symbolic::ProofReport| {
            let mut value = serde_json::to_value(report).unwrap();
            for key in ["elapsed_ms", "cache_hits", "solver_queries"] {
                value.as_object_mut().unwrap().remove(key);
            }
            value
        };
        assert_eq!(evidence(report), evidence(&fresh.report));
        run
    };
    let initial = check(original, "passed", None);
    for ty in ["u16", "i32"] {
        let changed = original.replacen("i16", ty, 1);
        let rejected = check(&changed, "failed", Some("contract-changed"));
        assert!(rejected.queries.is_empty());
        assert_eq!(rejected.report.cache_hits, 0);
    }
    for (target, invalid) in [("u16", "-1"), ("i8", "128")] {
        let narrowed = original.replace("convert<i16>", &format!("convert<{target}>"));
        let weak = check(&narrowed, "failed", Some("contract-insufficient"));
        let caller = "read.violation.smt2";
        assert_ne!(initial.queries[caller], weak.queries[caller]);
        assert_eq!(
            weak.report.functions[1]
                .concrete_counterexample_query
                .as_deref(),
            Some("unsat")
        );
        let faulty = narrowed.replace("{ 7 }", &format!("{{ {invalid} }}"));
        let failure = check(&faulty, "failed", Some("conversion-range"));
        assert_eq!(weak.queries[caller], failure.queries[caller]);
        assert!(failure.report.cache_hits > 0);
        assert!(failure.report.functions[1].counterexample_replayed);
        let d = &failure.report.diagnostics[0];
        assert_eq!(
            &faulty[d.start..d.end],
            format!("convert<{target}>(value())")
        );
        assert!(d.message.contains(invalid));
        let restored = check(original, "passed", None);
        assert_eq!(restored.report.solver_queries, 0);
        assert_eq!(restored.queries, initial.queries);
    }
}

#[test]
#[ignore = "requires Z3; CI runs with --include-ignored"]
fn modular_atomic_changes_preserve_protected_interfaces() {
    let source = "fn leaf(x: u64) -> u64 ensures result == x; { x } fn caller(x: u64) -> u64 ensures result == x; { leaf(x) }";
    let protected =
        serde_json::to_string(&baseline::snapshot(&syntax::parse(source).unwrap())).unwrap();
    let changed = source.replacen("{ x }", "{ x + 0 }", 1);
    let mut verifier = Verifier::modular(&symbolic::solver_path());
    let (report, chunk) = chunks::create(source, &changed, &protected, &mut verifier);
    assert_eq!(report.status, "passed");
    let (report, merged) = chunks::merge(source, &[chunk.unwrap()], &protected, &mut verifier);
    assert_eq!(report.status, "passed");
    assert!(merged.is_some());
    assert!(
        report
            .proofs
            .iter()
            .all(|p| p.proof_mode == symbolic::ProofMode::Modular)
    );
}

#[test]
#[ignore = "requires Z3; CI runs with --include-ignored"]
fn exact_contract_call_corpus_agrees_with_concrete_verification() {
    let solver = symbolic::solver_path();
    for constant in [0, 1, 3, 127, 255] {
        for operator in ["+", "-", "*", "/", "%"] {
            let source = format!(
                "fn leaf(x: u8) -> u8 ensures result == x {operator} {constant}; {{ x {operator} {constant} }} fn caller(x: u8) -> u8 ensures result == x {operator} {constant}; {{ leaf(x) }}"
            );
            let concrete = symbolic::prove(&source, None, &solver);
            let abstracted = Verifier::modular(&solver).prove(&source, None);
            assert_eq!(
                concrete.report.status, abstracted.report.status,
                "{source}: {:?}",
                abstracted.report.diagnostics
            );
            if concrete.report.status == "passed" {
                assert!(
                    abstracted
                        .report
                        .functions
                        .iter()
                        .all(|f| f.status == "verified")
                );
            }
        }
    }
}
