use gilt::{
    baseline, engine,
    symbolic::{Verifier, solver_path},
    syntax,
};

const POLICY: &str = include_str!("fixtures/threshold.gilt");

#[test]
#[ignore = "requires Z3"]
fn rounded_threshold_excludes_positive_infinity() {
    let mut program = syntax::parse(POLICY).unwrap();
    engine::typecheck(&mut program).unwrap();
    let review = serde_json::to_string(&baseline::snapshot(&program)).unwrap();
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
