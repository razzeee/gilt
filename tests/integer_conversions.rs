use gilt::{
    engine,
    symbolic::{Verifier, solver_path},
    syntax,
};

#[test]
fn widening_before_addition_preserves_every_mixed_byte_sum() {
    let source = "fn sum(a: i8, b: u8) -> i16 ensures result == a + b; {
        convert<i16>(a) + convert<i16>(b)
    }";
    let report = gilt::check(source, false);
    assert_eq!(report.status, "passed", "{report:?}");
    assert_eq!(report.functions[0].admitted_inputs, 65536);
    let mut program = syntax::parse(source).unwrap();
    engine::typecheck(&mut program).unwrap();
    for a in i8::MIN..=i8::MAX {
        for b in u8::MIN..=u8::MAX {
            let mut env = engine::Env::from([
                ("a".into(), engine::Value::Number(a.into())),
                ("b".into(), engine::Value::Number(b.into())),
            ]);
            let sum = engine::execute(&program.functions[0], &mut env, &program).unwrap();
            let expected = i16::from(a) + i16::from(b);
            assert_eq!(sum, engine::Value::Number(expected.into()), "{a} + {b}");
        }
    }

    let faulty = source.replace("convert<i16>(b)", "convert<i16>(convert<i8>(b))");
    let report = gilt::check(&faulty, false);
    let error = &report.diagnostics[0];
    assert_eq!(error.code, "conversion-range");
    assert_eq!(&faulty[error.start..error.end], "convert<i8>(b)");
    assert_eq!(
        error.counterexample.as_ref().unwrap()["b"],
        engine::Value::Number(128.into())
    );
}

#[test]
#[ignore = "requires Z3"]
fn widening_preserves_values_and_nested_failures_replay_in_evaluation_order() {
    let wide = "fn signed(x: i32) -> i64 ensures result == x; { convert<i64>(x) }
        fn unsigned(x: u32) -> i64 ensures result == x; { convert<i64>(x) }
        fn sum(x: i32, y: u32) -> i64 ensures result == x + y; { signed(x) + unsigned(y) }";
    for mut verifier in [
        Verifier::new(&solver_path()),
        Verifier::modular(&solver_path()),
    ] {
        let report = verifier.prove(wide, None).report;
        assert_eq!(report.status, "passed", "{report:?}");
        for (x, failing, range) in [
            (i64::MIN, "convert<u8>(x)", "0..=255"),
            (128, "convert<i8>(byte_value(convert<u8>(x)))", "-128..=127"),
            (256, "convert<u8>(x)", "0..=255"),
        ] {
            let source = format!("fn read(x: i64) -> i8
                requires (x >= 0 && x <= 127) || x == {x};
                ensures result == (if x == {x} {{ 0 }} else {{ x }}); {{
                if x >= 0 && x <= 127 {{ signed_value(convert<i8>(byte_value(convert<u8>(x)))) }} else {{ 0 }}
            }}
            fn byte_value(n: u8) -> u8 ensures result == n; {{ n }}
            fn signed_value(n: i8) -> i8 ensures result == n; {{ n }}");
            let report = verifier.prove(&source, None).report;
            assert_eq!(report.status, "passed", "{report:?}");
            let faulty = source.replace("if x >= 0 && x <= 127", "if true");
            let report = verifier.prove(&faulty, None).report;
            assert_eq!(report.status, "failed", "{report:?}");
            assert!(
                report
                    .functions
                    .iter()
                    .any(|f| f.name == "read" && f.counterexample_replayed)
            );
            let error = &report.diagnostics[0];
            let mut env = error.counterexample.clone().unwrap();
            assert_eq!(env["x"], engine::Value::Number(x.into()));
            let mut program = syntax::parse(&faulty).unwrap();
            engine::typecheck(&mut program).unwrap();
            let replay = engine::execute(&program.functions[0], &mut env, &program).unwrap_err();
            for d in [error, &replay] {
                assert_eq!(d.code, "conversion-range");
                assert_eq!(&faulty[d.start..d.end], failing);
                assert!(d.message.contains(&x.to_string()));
                assert!(d.message.contains(range), "{d:?}");
                assert!(
                    d.message.contains("check the range before converting"),
                    "{d:?}"
                );
            }
        }
    }
}

#[test]
fn conversions_preserve_exact_values_only_inside_the_destination_range() {
    let types: [(&str, i128, i128); 8] = [
        ("i8", -128, 127),
        ("u8", 0, 255),
        ("i16", -32768, 32767),
        ("u16", 0, 65535),
        ("i32", -2147483648, 2147483647),
        ("u32", 0, 4294967295),
        ("i64", -9223372036854775808, 9223372036854775807),
        ("u64", 0, 18446744073709551615),
    ];
    for (from, low, high) in types {
        for (to, min, max) in types {
            let expr = format!("convert<{to}>(x)");
            let source = format!("fn cast(x: {from}) -> {to} {{ {expr} }}");
            let mut program = syntax::parse(&source).unwrap();
            engine::typecheck(&mut program).unwrap();
            for x in [
                low,
                high,
                -1,
                0,
                min - 1,
                min,
                min + 1,
                max - 1,
                max,
                max + 1,
            ] {
                if !(low..=high).contains(&x) {
                    continue;
                }
                let expected = engine::Value::Number(x.into());
                let mut env = engine::Env::from([("x".into(), expected.clone())]);
                let result = engine::execute(&program.functions[0], &mut env, &program);
                if (min..=max).contains(&x) {
                    assert_eq!(result.unwrap(), expected, "{source} at {x}");
                } else {
                    let error = result.unwrap_err();
                    assert_eq!(error.code, "conversion-range");
                    assert_eq!(&source[error.start..error.end], expr);
                    assert!(
                        error
                            .message
                            .contains(&format!("cannot convert {x} to `{to}`"))
                    );
                    assert!(error.message.contains(&format!("{min}..={max}")));
                    assert!(
                        error.message.contains("check the range before converting"),
                        "{error:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn boolean_conversions_name_the_operand_and_destination() {
    for (from, to) in [("bool", "i64"), ("u32", "bool")] {
        let expr = format!("convert<{to}>(x)");
        let source = format!("fn f(x: {from}) -> {to} {{ {expr} }}");
        let report = gilt::examples(&source);
        let error = &report.diagnostics[0];
        assert_eq!(error.code, "type");
        assert_eq!(&source[error.start..error.end], expr);
        assert!(
            error.message.contains(&format!("`{from}` to `{to}`")),
            "{error:?}"
        );
    }
}

#[test]
fn conversion_errors_distinguish_shadowed_integers_from_named_types() {
    for declaration in ["record u16 { v: bool }", "enum u16 { Small, Large }"] {
        for (from, to) in [("u16", "uint16"), ("uint16", "u16")] {
            let expr = format!("convert<{to}>(x)");
            let source = format!("{declaration} fn f(x: {from}) -> {to} {{ {expr} }}");
            let report = gilt::examples(&source);
            let error = &report.diagnostics[0];
            assert_eq!(error.code, "type");
            assert_eq!(&source[error.start..error.end], expr);
            assert!(
                error.message.contains(&format!("`{from}` to `{to}`")),
                "{error:?}"
            );
        }

        let source = format!("{declaration} fn f(x: i8) -> uint16 {{ convert<uint16>(x) }}");
        let report = gilt::check(&source, false);
        let error = &report.diagnostics[0];
        assert_eq!(error.code, "conversion-range", "{error:?}");
        assert_eq!(&source[error.start..error.end], "convert<uint16>(x)");
        assert!(
            error.message.contains("cannot convert -128 to `uint16`"),
            "{error:?}"
        );
    }
}

#[test]
fn suggested_conversion_still_targets_the_integer_when_u16_is_shadowed() {
    for declaration in ["record u16 { v: bool }", "enum u16 { Small, Large }"] {
        let mut source = format!("{declaration} fn f(x: u8) -> uint16 {{ x }}");
        let report = gilt::examples(&source);
        let error = &report.diagnostics[0];
        assert_eq!(error.code, "type");
        assert_eq!(&source[error.start..error.end], "x");
        let repair = "convert<uint16>(value)";
        assert!(error.message.contains(repair), "{error:?}");
        source.replace_range(error.start..error.end, &repair.replace("value", "x"));
        let report = gilt::check(&source, false);
        assert_eq!(report.status, "passed", "{report:?}");
        assert_eq!(report.functions[0].admitted_inputs, 256);
    }
}

#[test]
fn implicit_promotions_point_to_the_operand_and_offer_a_checked_conversion() {
    for (source, expected, actual, range) in [
        (
            "fn f(a: i16, b: u16) -> i16 { a + b }",
            "i16",
            "u16",
            "-32768..=32767",
        ),
        (
            "fn f(b: i8) -> i64 { b }",
            "i64",
            "i8",
            "-9223372036854775808..=9223372036854775807",
        ),
        (
            "fn f(b: i32) -> u8 { take(b) } fn take(x: u8) -> u8 { x }",
            "u8",
            "i32",
            "0..=255",
        ),
    ] {
        let report = gilt::examples(source);
        let error = &report.diagnostics[0];
        assert_eq!(error.code, "type");
        assert_eq!(&source[error.start..error.end], "b");
        assert!(
            error
                .message
                .contains(&format!("expected `{expected}`, found `{actual}`"))
        );
        assert!(error.message.contains(range));
        assert!(
            error.message.contains(&format!("convert<{expected}>")),
            "{error:?}"
        );
    }
}
