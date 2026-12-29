use gilt::{
    engine::{self, Env, Value},
    syntax, web,
};

#[test]
fn web_emitters_reject_signed_expressions() {
    for (source, token) in [
        ("fn flip(x: i8) -> i8 { -x }", "i8"),
        (
            "fn entry() -> bool { below_zero(flip(1)) }
             fn flip(x: int8) -> i8 { -x }
             fn below_zero(x: i8) -> bool { x < 0 }",
            "int8",
        ),
        ("fn id(x: i8) -> i8 { x }", "i8"),
        ("fn valid() -> bool ensures -1 < 0; { true }", "-"),
    ] {
        let mut program = syntax::parse(source).unwrap();
        engine::typecheck(&mut program).unwrap();
        for emit in [web::emit, web::emit_runtime] {
            let error = emit(&program).unwrap_err();
            assert_eq!(error.code, "unsupported");
            assert!(error.message.contains("i8"));
            assert_eq!(&source[error.start..error.end], token);
        }
    }
}

#[test]
fn signed_negation_checks_only_evaluated_operations() {
    let source = "fn read(x: int8) -> i8 { x }
        fn flip(x: i8) -> i8 ensures result == (if x == -128 { x } else { -x }); {
            if x == -128 { x } else { -x }
        }
        test endpoints { flip(-128) == -128 && flip(127) == -127 && flip(-0) == 0 }
        test twice { --read(-5) == -5 && read(2) - -3 == 5 }
        test precedence { -read(-64) * -2 == -128 }
        test skip { true || -read(-128) == 0 }";
    let report = gilt::check(source, true);
    assert_eq!(report.status, "passed", "{report:?}");
    assert_eq!(report.tests_passed, 4);
    let formatted = syntax::format(source).unwrap();
    assert_eq!(syntax::format(&formatted).unwrap(), formatted);
    assert!(formatted.contains("fn read(x: i8) -> i8"));
    assert_eq!(gilt::check(&formatted, true).status, "passed");

    for expr in ["-x", "--128", "-(-128)", "-x - 1"] {
        let source = format!("fn flip(x: i8) -> i8 {{ {expr} }}");
        let report = gilt::check(&source, false);
        let error = &report.diagnostics[0];
        assert_eq!(error.code, "arithmetic");
        assert_eq!(
            &source[error.start..error.end],
            expr.trim_end_matches(" - 1")
        );
        assert_eq!(
            error.counterexample.as_ref().unwrap()["x"],
            Value::Number((-128).into())
        );
    }
}

#[test]
fn signed_literals_need_context_and_fit_even_in_skipped_branches() {
    for literal in ["-129", "128"] {
        let source = format!("fn f() -> i8 {{ if true {{ -128 }} else {{ {literal} }} }}");
        let report = gilt::check(&source, false);
        let error = &report.diagnostics[0];
        assert_eq!(error.code, "type");
        assert_eq!(&source[error.start..error.end], literal);
        assert!(error.message.contains("-128..=127"));
    }
    for source in [
        "test ambiguous { -1 < 0 }",
        "fn f() -> u8 { -0 }",
        "fn f(x: u8) -> u8 { -x }",
        "fn f(x: i8, y: u8) -> i8 { x + y }",
        "fn f() -> i8 { -(128) }",
    ] {
        assert_eq!(
            gilt::check(source, true).diagnostics[0].code,
            "type",
            "{source}"
        );
    }
}

#[test]
fn signed_division_and_remainder_match_widened_arithmetic_for_every_pair() {
    let source = "fn quotient(a: i8, b: i8) -> i8 { a / b }
                  fn remainder(a: i8, b: i8) -> i8 { a % b }";
    let mut program = syntax::parse(source).unwrap();
    engine::typecheck(&mut program).unwrap();
    let mut env = Env::new();
    for a in -128i16..=127 {
        for b in -128i16..=127 {
            env.insert("a".into(), Value::Number(a.into()));
            env.insert("b".into(), Value::Number(b.into()));
            for (function, (expr, expected)) in program
                .functions
                .iter()
                .zip([("a / b", a.checked_div(b)), ("a % b", a.checked_rem(b))])
            {
                let actual = engine::execute(function, &mut env, &program);
                if let Some(value) = expected.and_then(|n| i8::try_from(n).ok()) {
                    assert_eq!(
                        actual.unwrap(),
                        Value::Number(value.into()),
                        "{expr}: {a}, {b}"
                    );
                } else {
                    let error = actual.unwrap_err();
                    assert_eq!(error.code, "arithmetic");
                    assert_eq!(&source[error.start..error.end], expr);
                }
            }
        }
    }
}

#[test]
fn signed_temperature_matches_widened_sums_for_every_pair() {
    let source = "fn adjust(reading: i8, delta: int8) -> i8 { reading + delta }";
    let mut program = syntax::parse(source).unwrap();
    engine::typecheck(&mut program).unwrap();
    let mut env = Env::new();
    for reading in i8::MIN..=i8::MAX {
        for delta in i8::MIN..=i8::MAX {
            env.insert("reading".into(), Value::Number(reading.into()));
            env.insert("delta".into(), Value::Number(delta.into()));
            let actual = engine::execute(&program.functions[0], &mut env, &program);
            let sum = i16::from(reading) + i16::from(delta);
            if i8::try_from(sum).is_ok() {
                assert_eq!(actual.unwrap(), Value::Number(sum.into()));
            } else {
                let error = actual.unwrap_err();
                assert_eq!(error.code, "arithmetic");
                assert_eq!(&source[error.start..error.end], "reading + delta");
                assert!(error.message.contains(&sum.to_string()));
            }
        }
    }
}
