use gilt::{
    baseline, engine,
    symbolic::{Verifier, solver_path},
    syntax,
};

const POLICY: &str = include_str!("fixtures/threshold.gilt");
const DOUBLE: &str = include_str!("fixtures/threshold64.gilt");

fn review(source: &str) -> String {
    let mut program = syntax::parse(source).unwrap();
    engine::typecheck(&mut program).unwrap();
    serde_json::to_string(&baseline::snapshot(&program)).unwrap()
}

#[test]
fn double_review_protects_precision_and_the_threshold() {
    let protected = review(DOUBLE);
    for candidate in [
        DOUBLE.replace("f64", "f32"),
        DOUBLE.replace("9007199254740992.0", "9007199254740994.0"),
    ] {
        let run = Verifier::new("unused").prove(&candidate, Some(&protected));
        assert_eq!(run.report.diagnostics[0].code, "contract-changed");
        assert!(run.queries.is_empty());
    }
}

#[test]
#[ignore = "requires Z3"]
fn binary64_threshold_rounds_the_halfway_sum_down() {
    for mut verifier in [
        Verifier::new(&solver_path()),
        Verifier::modular(&solver_path()),
    ] {
        let protected = review(DOUBLE);
        let report = verifier.prove(DOUBLE, Some(&protected)).report;
        assert_eq!(report.status, "passed", "{report:?}");
        assert_eq!(report.functions[0].non_vacuity, "sat");
        assert_eq!(report.functions[0].counterexample_query, "unsat");
        let broken = DOUBLE.replace("x + 1.0", "x + 2.0");
        let failure = verifier.prove(&broken, Some(&protected)).report;
        assert!(failure.functions[0].counterexample_replayed, "{failure:?}");
        let inputs = failure.diagnostics[0].counterexample.as_ref().unwrap();
        assert_eq!(
            serde_json::to_value(&inputs["x"]).unwrap(),
            serde_json::json!({"type":"f64","bits":"0x4340000000000000"})
        );
    }
}

#[test]
#[ignore = "requires Z3"]
fn modular_admission_uses_the_concrete_binary64_provider() {
    let source = "fn next(x: f64) -> f64 { x + 1.0 }
        fn halfway(x: f64) -> bool
        requires x == 9007199254740992.0 && next(x) == x;
        ensures result == (x + 1.0 == x);
        { x.is_finite }";
    let protected = review(source);
    let mut verifier = Verifier::modular(&solver_path());
    let report = verifier.prove(source, Some(&protected)).report;
    assert_eq!(report.status, "passed", "{report:?}");
    assert_eq!(report.functions[1].non_vacuity, "sat");
    let changed = source.replace("{ x + 1.0 }", "{ x + 2.0 }");
    let report = verifier.prove(&changed, Some(&protected)).report;
    assert_eq!(report.functions[1].non_vacuity, "unsat");
    assert_eq!(report.diagnostics[0].code, "vacuous-contract");
}

#[test]
#[ignore = "requires Z3"]
fn binary64_contract_keeps_the_increment_above_the_binary32_boundary() {
    let source = "fn next(x: f64) -> f64
        requires x.is_finite;
        ensures result == x + 1.0;
        { x + 1.0 }
        fn exact(x: f64) -> bool
        requires x == 16777216.0;
        ensures result;
        { next(x) > x }";
    let report = Verifier::modular(&solver_path()).prove(source, None).report;
    assert_eq!(report.status, "passed", "{report:?}");
}

#[test]
#[ignore = "requires Z3"]
fn binary64_provider_edits_and_restoration_match_clean_proofs() {
    let source = "fn next(x: f64) -> f64 { x + 1.0 }
        fn halfway(x: f64) -> bool
        requires x == 9007199254740992.0;
        ensures result;
        { next(x) == x }";
    let protected = review(source);
    let broken = source.replace("x + 1.0", "x + 2.0");
    let shifted = format!("\n{}", broken.replace("f64", "float64"));
    let mut verifier = Verifier::new(&solver_path());
    assert_eq!(
        verifier.prove(source, Some(&protected)).report.status,
        "passed"
    );
    for (candidate, expected) in [
        (broken.as_str(), "failed"),
        (shifted.as_str(), "failed"),
        (source, "passed"),
    ] {
        let warm = verifier.prove(candidate, Some(&protected)).report;
        let clean = Verifier::new(&solver_path())
            .prove(candidate, Some(&protected))
            .report;
        assert_eq!(warm.status, expected, "{warm:?}");
        assert!(warm.cache_hits > 0);
        assert_eq!(warm.status, clean.status);
        assert_eq!(warm.source_sha256, baseline::hash(candidate));
        assert_eq!(warm.query_sha256, clean.query_sha256);
        assert_eq!(
            serde_json::json!(warm.functions),
            serde_json::json!(clean.functions)
        );
        assert_eq!(
            serde_json::json!(warm.diagnostics),
            serde_json::json!(clean.diagnostics)
        );
        if expected == "failed" {
            assert!(warm.functions[1].counterexample_replayed);
            let error = &warm.diagnostics[0];
            assert_eq!(error.code, "postcondition");
            assert_eq!(&candidate[error.start..error.end], "result");
            assert_eq!(
                error.counterexample.as_ref().unwrap()["x"],
                engine::Value::F64(0x4340000000000000)
            );
        }
    }
}

#[test]
#[ignore = "requires Z3"]
fn rounded_threshold_excludes_positive_infinity() {
    let review = review(POLICY);
    let broken = POLICY.replace("x.is_finite && x +", "x +");
    for mut verifier in [
        Verifier::new(&solver_path()),
        Verifier::modular(&solver_path()),
    ] {
        let report = verifier.prove(POLICY, Some(&review)).report;
        assert_eq!(report.status, "passed", "{report:?}");
        assert_eq!(report.functions[0].non_vacuity, "sat");
        assert_eq!(report.functions[0].counterexample_query, "unsat");
        let failure = verifier.prove(&broken, Some(&review)).report;
        assert!(failure.functions[0].counterexample_replayed, "{failure:?}");
        let inputs = failure.diagnostics[0].counterexample.as_ref().unwrap();
        assert_eq!(
            serde_json::to_value(&inputs["x"]).unwrap(),
            serde_json::json!({"type":"f32","bits":"0x7f800000"})
        );
    }
}

#[test]
#[ignore = "requires Z3"]
fn signed_zero_and_nan_witnesses_replay() {
    let source = "fn sign(x: f32) -> bool
        requires x == 0.0;
        ensures result;
        { 1.0 / x > 0.0 }
        fn ordered(x: f32) -> bool
        requires x.is_nan;
        ensures result;
        { x == x }";
    let report = Verifier::new(&solver_path()).prove(source, None).report;
    assert_eq!(report.functions.len(), 2, "{report:?}");
    assert!(report.functions.iter().all(|f| f.counterexample_replayed));
    let input = |i: usize| report.diagnostics[i].counterexample.as_ref().unwrap()["x"].clone();
    assert_eq!(input(0), engine::Value::F32(0x80000000));
    let engine::Value::F32(bits) = input(1) else {
        panic!("{report:?}");
    };
    assert!(f32::from_bits(bits).is_nan());
}

#[test]
#[ignore = "requires Z3"]
fn calls_use_rounded_contracts_and_require_admission() {
    let source = "fn next(x: f32) -> f32
        requires x.is_finite;
        ensures result == x + 1.0;
        { x + 1.0 }
        fn halfway(x: f32) -> bool
        requires x == 16777216.0;
        ensures result;
        { next(x) == x }";
    let mut verifier = Verifier::modular(&solver_path());
    let report = verifier.prove(source, None).report;
    assert_eq!(report.status, "passed", "{report:?}");
    let weak = source.replace("ensures result == x + 1.0;", "");
    let report = verifier.prove(&weak, None).report;
    assert_eq!(report.diagnostics[0].code, "contract-insufficient");
    let invalid = source.replace("x == 16777216.0", "x.is_infinite");
    let report = verifier.prove(&invalid, None).report;
    assert!(report.functions[1].counterexample_replayed, "{report:?}");
}

#[test]
fn floating_remainder_is_unsupported_before_solving() {
    let report = Verifier::new("unused")
        .prove("fn rem(x: f32) -> f32 { x % 1.0 }", None)
        .report;
    assert_eq!(report.status, "failed");
    assert_eq!(report.diagnostics[0].code, "unsupported");
    assert_eq!(report.solver_queries, 0);
}
