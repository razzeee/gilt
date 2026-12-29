use super::*;
use std::fmt::Write;

const PACKET: &str = include_str!("../../examples/packet_length.gilt");

#[test]
fn slice_prefix_comparisons_count_toward_the_expansion_limit() {
    let program = Program::default();
    for remaining in [3, 2] {
        let mut encoder = Encoder {
            program: &program,
            induction: None,
            definitions: Vec::new(),
            result_sort: None,
            nodes: MAX_NODES - remaining,
            mode: ProofMode::Inline,
            assumptions: Vec::new(),
            callees: BTreeSet::new(),
            strings: Default::default(),
        };
        encoder.label_input("s");
        let term = |value: &str| Term {
            value: value.into(),
            safe: "true".into(),
        };
        let slice = encoder.slice(term("s"), term("0"), term("1"));
        if remaining == 3 {
            slice.unwrap();
        } else {
            assert_eq!(
                slice.unwrap_err(),
                "symbolic string expansion limit exceeded"
            );
        }
    }
}

#[test]
fn conversion_preserves_identifiers_and_evaluates_nested_operands_once() {
    let nested = (0..18).fold("convert(7)".to_owned(), |arg, _| {
        format!("convert<byte>({arg})")
    });
    let source = format!(
        "fn convert(x: u8) -> u8 requires x < 255; {{ x + 1 }}
        fn below(convert: u8, uint16: u8) -> bool {{ convert<uint16 }}
        test convert {{ below(1, 2) && convert(0)<2 && {nested} == 8 }}"
    );
    let formatted = crate::syntax::format(&source).unwrap();
    assert!(formatted.contains("convert<u8>(convert(7))"));
    assert_eq!(crate::syntax::format(&formatted).unwrap(), formatted);
    for source in [
        &source[..],
        &formatted,
        "fn convert<T>(x: T) -> bool { true }
        test generic { convert<u8>(0) }",
    ] {
        let report = crate::examples(source);
        assert_eq!(report.tests_passed, 1, "{report:?}");
    }
}

#[test]
fn conversion_checks_signed_bounds_and_rejects_nonintegers() {
    for (source, expression) in [
        ("fn f(x: i8) -> u8 { convert<u8>(x) }", "convert<u8>(x)"),
        ("fn f(x: u8) -> i8 { convert<i8>(x) }", "convert<i8>(x)"),
        (
            "fn f(x: u8) -> u8 ensures convert<u8>(x + 1) > x; { x }",
            "convert<u8>(x + 1)",
        ),
    ] {
        let report = crate::check(source, false);
        let error = &report.diagnostics[0];
        assert_eq!(error.code, "conversion-range");
        assert_eq!(&source[error.start..error.end], expression);
    }
    for source in [
        "fn f(x: bool) -> u8 { convert<u8>(x) }",
        "fn f(x: u8) -> bool { convert<bool>(x) }",
        "fn f(x: Option<u8>) -> u8 { convert<u8>(x) }",
        "fn f(x: u8) -> u16 { convert<u8>(x) }",
    ] {
        assert_eq!(
            crate::check(source, false).diagnostics[0].code,
            "type",
            "{source}"
        );
    }
}

#[test]
fn unsupported_targets_reject_conversion_even_with_supported_signature_types() {
    let source = "fn narrow(x: u64) -> u8 { convert<u8>(x) }";
    let mut program = crate::syntax::parse(source).unwrap();
    engine::typecheck(&mut program).unwrap();
    let error = program.reject_uncompiled_integers("export").unwrap_err();
    assert_eq!(error.code, "unsupported");
    assert_eq!(&source[error.start..error.end], "convert<u8>(x)");
}

#[test]
#[ignore = "requires Z3"]
fn conversion_checks_only_the_final_mathematical_value_in_contracts() {
    let source = "fn wide(x: u8) -> u64
        ensures convert<u8>(x + 18446744073709551616 - 18446744073709551616) == result;
        { convert<u64>(x) }";
    let report = crate::check(source, false);
    assert_eq!(report.status, "passed", "{report:?}");
    let report = prove(source, None, &solver_path()).report;
    assert_eq!(report.status, "passed", "{report:?}");
    let faulty = source
        .replace(" - 18446744073709551616", "")
        .replace("== result", "> result");
    let report = prove(&faulty, None, &solver_path()).report;
    assert_eq!(report.diagnostics[0].code, "conversion-range", "{report:?}");
}

#[test]
#[ignore = "requires Z3"]
fn packet_length_guard_proves_and_removal_replays_at_conversion() {
    let reviewed = crate::syntax::parse(PACKET).unwrap();
    let trusted = serde_json::to_string(&baseline::protected_snapshot(&reviewed).unwrap()).unwrap();
    let faulty = PACKET.replace(
        "if (length <= 255) { Some(convert<u8>(length)) } else { None }",
        "Some(convert<u8>(length))",
    );
    let mut program = crate::syntax::parse(&faulty).unwrap();
    engine::typecheck(&mut program).unwrap();
    let exhaustive = crate::check(&faulty, false);
    let failure = &exhaustive.diagnostics[0];
    assert_eq!(failure.code, "conversion-range");
    assert_eq!(
        failure.counterexample.as_ref().unwrap()["length"],
        Value::Number(256.into())
    );
    for mut verifier in [
        Verifier::new(&solver_path()),
        Verifier::modular(&solver_path()),
    ] {
        let report = verifier.prove(PACKET, Some(&trusted)).report;
        assert_eq!(report.status, "passed", "{report:?}");
        let report = verifier.prove(&faulty, Some(&trusted)).report;
        assert_eq!(report.status, "failed", "{report:?}");
        let error = &report.diagnostics[0];
        assert_eq!(error.code, "conversion-range", "{error:?}");
        let mut inputs = error.counterexample.clone().unwrap();
        let Value::Number(length) = &inputs["length"] else {
            panic!()
        };
        assert!((256.into()..=65535.into()).contains(length));
        let replay = engine::execute(&program.functions[0], &mut inputs, &program).unwrap_err();
        assert_eq!(replay.code, error.code);
        for d in [error, &replay] {
            assert_eq!(&faulty[d.start..d.end], "convert<u8>(length)");
        }
    }
}

#[test]
fn packet_length_matches_checked_byte_conversion_for_every_length() {
    use crate::syntax::Case;
    assert_eq!(crate::syntax::format(PACKET).unwrap(), PACKET);
    let report = crate::check(PACKET, false);
    assert_eq!(report.status, "passed", "{report:?}");
    assert_eq!(report.functions[0].admitted_inputs, 65536);
    let mut program = crate::syntax::parse(PACKET).unwrap();
    engine::typecheck(&mut program).unwrap();
    for length in 0..=u16::MAX {
        let mut env = Env::from([("length".into(), Value::Number(length.into()))]);
        let expected = match u8::try_from(length) {
            Ok(byte) => Value::Tagged(Case::Some, Some(Box::new(Value::Number(byte.into())))),
            Err(_) => Value::Tagged(Case::None, None),
        };
        assert_eq!(
            engine::execute(&program.functions[0], &mut env, &program).unwrap(),
            expected,
            "length {length}"
        );
    }
}

#[test]
#[ignore = "requires Z3; set GILT_TEST_CVC5 to compare cvc5 models"]
fn replay_solver_models_at_integer_boundaries() {
    for (source, expected) in [
        (include_str!("../../examples/broken.proof"), 255),
        (
            "fn identity(x:u64)->u64 ensures result==x; {if x==18446744073709551615 {0} else {x}}",
            u64::MAX,
        ),
    ] {
        let mut program = crate::syntax::parse(source).unwrap();
        engine::validate(&mut program).unwrap();
        let f = &program.functions[0];
        let (_, violation, _) = queries(&program, f, ProofMode::Inline).unwrap();
        let (inputs, query) = model(
            &program,
            &Solver::new(&solver_path()),
            &violation,
            &f.params,
        )
        .unwrap();
        let check = |inputs: Env| {
            assert_eq!(inputs["x"], Value::Number(expected.into()));
            assert!(engine::replay(f, &inputs, &program).is_some());
        };
        check(inputs);
        if let Ok(path) = std::env::var("GILT_TEST_CVC5") {
            let output = process(
                &path,
                &["--lang=smt2", "--produce-models", "--tlimit-per=5000"],
                &query.replace("(set-option :timeout 5000)\n", ""),
            )
            .unwrap();
            check(decode_model(&program, &output, &f.params).unwrap());
        }
    }
}

#[test]
#[ignore = "requires Z3"]
fn symbolic_paths_include_every_concrete_byte_state() {
    let mut program =
        crate::syntax::parse("fn step(x:u8) -> u8 { if x < 128 { x * 2 } else { 255 - x } }")
            .unwrap();
    engine::validate(&mut program).unwrap();
    let f = &program.functions[0];
    let Kind::If(guard, yes, no) = &f.body.kind else {
        unreachable!()
    };
    let mut encoder = Encoder {
        program: &program,
        induction: None,
        definitions: Vec::new(),
        result_sort: None,
        nodes: 0,
        mode: ProofMode::Inline,
        assumptions: Vec::new(),
        callees: BTreeSet::new(),
        strings: Default::default(),
    };
    let names = BTreeMap::from([("x".into(), "x".into())]);
    let branch = encoder.term(guard, &names, false).unwrap();
    let body = encoder.term(&f.body, &names, false).unwrap();
    let mut query = format!(
        "(declare-const x Int)\n{}\n",
        encoder.definitions.join("\n")
    );
    for x in 0..=u8::MAX {
        let env = Env::from([("x".into(), Value::Number(x.into()))]);
        let Value::Bool(condition) = engine::eval(guard, &env, &program, false).unwrap() else {
            unreachable!()
        };
        let arm = if condition { yes } else { no };
        let Value::Number(value) = engine::eval(arm, &env, &program, false).unwrap() else {
            unreachable!()
        };
        assert_eq!(condition, x < 128);
        assert_eq!(value, BigInt::from(if x < 128 { x * 2 } else { 255 - x }));
        writeln!(
            query,
            "(push 1)\n(assert (and (= x {x}) {} (= {} {condition}) {} (= {} {value})))\n(check-sat)\n(pop 1)",
            branch.safe, branch.value, body.safe, body.value
        ).unwrap();
    }
    let solve = |text| process(&solver_path(), &["-in", "-smt2"], text).unwrap();
    assert_eq!(solve(&query), "sat\n".repeat(256));
    let mutant = query.replace("(< ", "(<= ");
    assert_eq!(
        solve(&mutant),
        format!("{}unsat\n{}", "sat\n".repeat(128), "sat\n".repeat(127))
    );
}
