use gilt::{engine, engine::Value, syntax};

const GUARDED: &str = include_str!("fixtures/guarded_readings.gilt");

#[test]
#[ignore = "requires Z3"]
fn byte_guards_exclude_exactly_the_first_invalid_readings() {
    let mut program = syntax::parse(GUARDED).unwrap();
    engine::typecheck(&mut program).unwrap();
    let review = serde_json::to_string(&gilt::baseline::snapshot(&program)).unwrap();
    let solver = gilt::symbolic::solver_path();
    for mut verifier in [
        gilt::symbolic::Verifier::new(&solver),
        gilt::symbolic::Verifier::modular(&solver),
    ] {
        let report = verifier.prove(GUARDED, Some(&review)).report;
        assert_eq!(report.status, "passed", "{report:?}");
        for function in &report.functions {
            assert_eq!(function.non_vacuity, "sat");
            assert_eq!(function.counterexample_query, "unsat");
        }
        for (index, guard, weak, bits) in [
            (0, "> -1.0", ">= -1.0", Value::F32(0xbf800000)),
            (0, "< 256.0", "<= 256.0", Value::F32(0x43800000)),
            (1, "> -129.0", ">= -129.0", Value::F64(0xc060200000000000)),
            (1, "< 128.0", "<= 128.0", Value::F64(0x4060000000000000)),
            (2, "> -129.0", ">= -129.0", Value::F32(0xc3010000)),
            (2, "< 128.0", "<= 128.0", Value::F32(0x43000000)),
            (3, "> -1.0", ">= -1.0", Value::F64(0xbff0000000000000)),
            (3, "< 256.0", "<= 256.0", Value::F64(0x4070000000000000)),
        ] {
            let mut broken = GUARDED.to_owned();
            let (body, _) = broken.match_indices("if x.is_finite").nth(index).unwrap();
            let start = body + broken[body..].find(guard).unwrap();
            broken.replace_range(start..start + guard.len(), weak);
            let shifted = format!("\n{broken}");
            for (candidate, cached) in [(&broken, false), (&shifted, true)] {
                let failure = verifier.prove(candidate, Some(&review)).report;
                assert_eq!(failure.status, "failed", "{failure:?}");
                if cached {
                    assert!(failure.cache_hits > 0);
                    assert_eq!(failure.solver_queries, 1, "{failure:?}");
                }
                assert!(
                    failure.functions[index].counterexample_replayed,
                    "{failure:?}"
                );
                let error = &failure.diagnostics[0];
                assert_eq!(error.code, "conversion-range");
                let conversion = match index {
                    0 | 3 => "convert<u8>(x)",
                    _ => "convert<i8>(x)",
                };
                assert_eq!(&candidate[error.start..error.end], conversion);
                assert_eq!(error.counterexample.as_ref().unwrap()["x"], bits);
            }
        }
    }
}

#[test]
fn float_conversions_require_explicit_numeric_types() {
    for source in [
        "fn bad(x: bool) -> f32 { convert<f32>(x) }",
        "fn bad(x: f64) -> bool { convert<bool>(x) }",
        "fn bad() -> i32 { convert<i32>(1.5) }",
        "fn bad(x: u32) -> f32 { x }",
        "fn bad(x: f64) -> i32 { x }",
    ] {
        assert_eq!(
            gilt::examples(source).diagnostics[0].code,
            "type",
            "{source}"
        );
    }
}

#[test]
fn conversion_targets_supply_precision_for_literals() {
    let source = "fn value() -> f32 ensures result == convert<f32>(16777217); {
            convert<f32>(16777217)
        }
        test literals {
            value() == 16777216.0 &&
            convert<f64>(-9007199254740993) == -9007199254740992.0 &&
            convert<i8>(convert<f64>(-128.75)) == -128
        }";
    let report = gilt::examples(source);
    assert_eq!(report.status, "passed", "{report:?}");
}

#[test]
fn nested_float_conversions_cannot_reach_integer_proofs_or_exports() {
    for ty in ["f32", "f64"] {
        let source = format!("fn round(x: u8) -> u8 {{ convert<u8>(convert<{ty}>(x)) }}");
        let proof = gilt::symbolic::prove(&source, None, "unused");
        assert_eq!(proof.report.diagnostics[0].code, "unsupported");
        assert!(proof.queries.is_empty());
        let mut program = syntax::parse(&source).unwrap();
        engine::typecheck(&mut program).unwrap();
        let start = source.find(&format!("convert<{ty}>")).unwrap();
        let end = start + "convert<f32>(x)".len();
        let error = gilt::native::emit(&program).unwrap_err();
        assert!(
            error.contains(&format!("`u8` to `{ty}` at bytes {start}..{end}")),
            "{error}"
        );
        assert!(gilt::llvm::emit(&program).unwrap_err().contains(ty));
        assert!(gilt::web::emit(&program).unwrap_err().message.contains(ty));
    }
}

#[test]
fn induction_cannot_prove_that_float_round_trips_preserve_integer_state() {
    for (state, float, initial, rounded) in [
        ("u32", "f32", "16777217", "16777216"),
        ("i32", "f32", "-16777217", "-16777216"),
        ("u64", "f64", "9007199254740993", "9007199254740992"),
        ("i64", "f64", "-9007199254740993", "-9007199254740992"),
    ] {
        let source = format!(
            "fn initial(s: {state}) -> bool {{ s == {initial} }}
             fn invariant(s: {state}) -> bool {{ s == {initial} }}
             fn admitted(s: {state}, e: bool) -> bool {{ true }}
             fn step(s: {state}, e: bool) -> {state} {{ convert<{state}>(convert<{float}>(s)) }}
             test rounding {{ step({initial}, true) == {rounded} }}"
        );
        let examples = gilt::examples(&source);
        assert_eq!(examples.status, "passed", "{source}: {examples:?}");
        assert_eq!(examples.tests_passed, 1);
        let report = gilt::symbolic::induction::prove(&source);
        assert_eq!(
            report.initial, "passed",
            "{source}: {:?}",
            report.diagnostic
        );
        assert_eq!(report.step, "incomplete", "{source}");
        assert_eq!(report.status, "incomplete");
        let error = report.diagnostic.unwrap();
        assert_eq!(error.code, "proof-inconclusive");
        assert!(error.message.contains("floating-point conversion"));
    }
}

#[test]
fn induction_preserves_exact_integer_round_trips() {
    for intermediate in ["i16", "u16", "i32", "u32", "i64", "u64"] {
        let source = format!(
            "fn initial(s: u8) -> bool {{ s == 255 }}
             fn invariant(s: u8) -> bool {{ s == 255 }}
             fn admitted(s: u8, e: bool) -> bool {{ true }}
             fn step(s: u8, e: bool) -> u8 {{ convert<u8>(convert<{intermediate}>(s)) }}"
        );
        let report = gilt::symbolic::induction::prove(&source);
        assert_eq!(report.status, "passed", "{source}: {:?}", report.diagnostic);
    }
}

#[test]
fn proofs_reject_float_conversions_in_contracts_and_to_wider_integers() {
    for (source, expression) in [
        (
            "fn reading(x: f32) -> bool ensures result == (convert<i8>(x) == 0); { false }",
            "convert<i8>(x)",
        ),
        (
            "fn reading(x: f64) -> i16 { convert<i16>(x) }",
            "convert<i16>(x)",
        ),
    ] {
        let proof = gilt::symbolic::prove(source, None, "unused");
        let error = &proof.report.diagnostics[0];
        assert_eq!(error.code, "unsupported");
        assert_eq!(&source[error.start..error.end], expression);
        assert!(proof.queries.is_empty());
    }
}

#[test]
fn integer_bounds_apply_after_truncation() {
    for (from, to, input, expected) in [
        ("f32", "i8", "-128.75", "-128"),
        ("f64", "i8", "127.875", "127"),
        ("f32", "u8", "-0.75", "0"),
        ("f64", "u8", "255.999", "255"),
        (
            "f64",
            "i64",
            "-9223372036854775808.0",
            "-9223372036854775808",
        ),
        ("f64", "i64", "9223372036854774784.0", "9223372036854774784"),
        (
            "f64",
            "u64",
            "18446744073709549568.0",
            "18446744073709549568",
        ),
    ] {
        let source = format!(
            "fn whole(x: {from}) -> {to} ensures result == convert<{to}>(x); {{ convert<{to}>(x) }}
             test boundary {{ whole({input}) == {expected} }}"
        );
        let report = gilt::examples(&source);
        assert_eq!(report.status, "passed", "{source}: {report:?}");
    }
    for (from, to, input) in [
        ("f32", "i8", "0.0 / 0.0"),
        ("f64", "i64", "1.0 / 0.0"),
        ("f32", "u64", "-1.0 / 0.0"),
        ("f64", "i8", "-129.0"),
        ("f32", "i8", "128.0"),
        ("f32", "u8", "-1.0"),
        ("f64", "i64", "-9223372036854777856.0"),
        ("f64", "i64", "9223372036854775807.0"),
        ("f64", "u64", "18446744073709551616.0"),
    ] {
        let expr = format!("convert<{to}>(x)");
        let source =
            format!("fn whole(x: {from}) -> {to} {{ {expr} }} test bad {{ whole({input}) == 0 }}");
        let report = gilt::examples(&source);
        let error = &report.diagnostics[0];
        assert_eq!(error.code, "conversion-range", "{source}: {report:?}");
        assert_eq!(&source[error.start..error.end], expr);
    }
}

#[test]
fn narrowing_rejects_finite_overflow_but_preserves_nonfinite_values() {
    let narrow = "fn narrow(x: f64) -> f32 { convert<f32>(x) }";
    let source = format!(
        "{narrow}
        test special {{
            narrow(3.4028234663852886e38) == 3.4028235e38 &&
            narrow(1.0 / 0.0).is_infinite && narrow(0.0 / 0.0).is_nan
        }}"
    );
    assert_eq!(gilt::examples(&source).status, "passed");
    for input in ["3.4028235677973366e38", "-1e300"] {
        let source = format!("{narrow} test overflow {{ narrow({input}).is_infinite }}");
        let report = gilt::examples(&source);
        let error = &report.diagnostics[0];
        assert_eq!(error.code, "conversion-range");
        assert_eq!(&source[error.start..error.end], "convert<f32>(x)");
    }
}

#[test]
fn conversions_round_directly_to_the_destination_precision() {
    for (from, to, input, expected) in [
        ("u32", "float32", "16777217", Value::F32(0x4b800000)),
        ("i32", "f32", "-16777219", Value::F32(0xcb800002)),
        ("u64", "f32", "9223372586610589697", Value::F32(0x5f000001)),
        (
            "u64",
            "float64",
            "9007199254740993",
            Value::F64(0x4340000000000000),
        ),
        (
            "f64",
            "f32",
            "1.000000059604644775390625",
            Value::F32(0x3f800000),
        ),
        ("f64", "f32", "1.000000059604645", Value::F32(0x3f800001)),
        ("f64", "f32", "-0.0", Value::F32(0x80000000)),
        ("f32", "f64", "-0.0", Value::F64(0x8000000000000000)),
        ("f64", "f32", "-5e-324", Value::F32(0x80000000)),
        ("f32", "f64", "1e-45", Value::F64(0x36a0000000000000)),
    ] {
        let source = format!(
            "fn reading(x: {from}) -> {to} {{ convert<{to}>(x) }}
             fn sample() -> {to} {{ reading({input}) }}"
        );
        let formatted = syntax::format(&source).unwrap();
        assert_eq!(syntax::format(&formatted).unwrap(), formatted);
        let mut program = syntax::parse(&formatted).unwrap();
        engine::typecheck(&mut program).unwrap();
        let actual = engine::execute(&program.functions[1], &mut engine::Env::new(), &program);
        assert_eq!(actual.unwrap(), expected, "{source}");
    }
}
