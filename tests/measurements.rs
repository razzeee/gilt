use gilt::{engine, syntax};

#[test]
fn rounding_depends_on_the_declared_precision() {
    let source = "fn single(x: f32) -> f32 { 1.0 + x }
        fn double(x: float64) -> f64
            ensures result == x + 1.0;
        { x + 1.0 }
        test precision {
            single(16777216.0) == 16777216.0 &&
            double(16777216.0) == 16777217.0 &&
            double(9007199254740992.0) == 9007199254740992.0 &&
            double(9007199254740994.0) == 9007199254740996.0
        }";
    let report = gilt::examples(source);
    assert_eq!(report.status, "passed", "{report:?}");
    let faulty = source.replace("{ x + 1.0 }", "{ x }");
    assert_eq!(gilt::examples(&faulty).diagnostics[0].code, "postcondition");
}

#[test]
fn double_precision_operations_preserve_the_expected_bits() {
    for (expression, bits) in [
        ("16777216.0 + 1.0", 0x4170000010000000),
        ("9007199254740993.0", 0x4340000000000000),
        ("9007199254740993.0000000001", 0x4340000000000001),
        ("9007199254740992.0 + 1.0 - 9007199254740992.0", 0),
        ("134217729.0 * 134217729.0 - 18014398777917440.0", 0),
        ("1.0 / 3.0", 0x3fd5555555555555),
        ("5e-324 + 5e-324", 2),
        ("2.2250738585072014e-308 * 0.5", 0x0008000000000000),
        ("1e-323 / 2.0", 1),
        ("-0e0", 0x8000000000000000),
        ("-(1.0 - 1.0)", 0x8000000000000000),
        ("-5e-324 / 2.0", 0x8000000000000000),
        ("1.0 / -0.0", 0xfff0000000000000),
        ("1e308 * 2.0", 0x7ff0000000000000),
    ] {
        let source = format!(
            "fn read(x: float64) -> f64 {{ x }}
             fn sample() -> float64 {{ read(if true {{ {expression} }} else {{ 2.0 }}) }}"
        );
        let mut program = syntax::parse(&source).unwrap();
        engine::typecheck(&mut program).unwrap();
        let actual =
            engine::execute(&program.functions[1], &mut engine::Env::new(), &program).unwrap();
        assert_eq!(actual, engine::Value::F64(bits), "{expression}");
    }
}

#[test]
fn precision_cannot_change_implicitly() {
    for source in [
        "fn bad(x: f32, y: f64) -> f64 { x + y }",
        "fn bad(x: f32, y: f64) -> bool { y == x }",
        "fn bad(x: f32, y: f64) -> f32 { if true { x } else { y } }",
        "fn bad(x: float32) -> float64 { x }",
        "fn read(x: f32) -> f32 { x } fn bad(y: f64) -> f32 { read(y) }",
        "fn bad(x: f64, y: f32) -> f64 ensures result >= y; { x }",
    ] {
        let report = gilt::examples(source);
        assert_eq!(report.status, "failed", "{source}");
        let d = &report.diagnostics[0];
        assert_eq!(d.code, "type");
        assert!(
            d.message.contains("f32") && d.message.contains("f64"),
            "{d:?}"
        );
    }
}

#[test]
fn double_precision_names_remain_identifiers() {
    let source = "fn float64(f64: float64) -> float64 { f64 }
        fn f64(float64: u8) -> u8 { float64 }
        test float64 { float64(1.0) == 1.0 && f64(2) == 2 }";
    let (formatted, hint) = syntax::format_with_hint(source).unwrap();
    assert!(hint.unwrap().message.contains("`f64` for `float64`"));
    assert!(formatted.contains("fn float64(f64: f64) -> f64"));
    assert!(formatted.contains("fn f64(float64: u8) -> u8"));
    assert_eq!(gilt::examples(&formatted).status, "passed");

    let shadowed = "record f64 { v: bool }
        fn flag(x: f64) -> bool { x.v }
        fn read(x: float64) -> float64 { x }";
    let formatted = syntax::format(shadowed).unwrap();
    assert!(formatted.contains("fn read(x: float64) -> float64"));
    assert_eq!(gilt::examples(&formatted).status, "passed");
}

#[test]
fn double_precision_samples_do_not_claim_proofs_or_exports() {
    let source = "fn read(x: f64) -> f64 { x }
        test sample { read(5e-324) > 0.0 }";
    let report = gilt::check(source, true);
    assert_eq!(report.tests_passed, 1);
    assert_eq!(report.functions[0].status, "inconclusive");
    assert_eq!(report.diagnostics[0].code, "verification-limit");
    let proof = gilt::symbolic::prove(source, None, "unused");
    assert_eq!(proof.report.diagnostics[0].code, "unsupported");
    assert!(proof.report.diagnostics[0].message.contains("f64"));
    assert!(proof.queries.is_empty());
    let mut program = syntax::parse(source).unwrap();
    engine::typecheck(&mut program).unwrap();
    assert!(gilt::native::emit(&program).unwrap_err().contains("f64"));
    assert!(gilt::llvm::emit(&program).unwrap_err().contains("f64"));
    assert!(
        gilt::web::emit(&program)
            .unwrap_err()
            .message
            .contains("f64")
    );
}

#[test]
fn rounding_changes_the_result_of_a_concrete_contract() {
    let source = "fn read() -> f32 ensures result == 1.00000011920928955078125; {
        1.000000059604644775390626
    }";
    assert_eq!(gilt::check(source, false).status, "passed");
    let faulty = source.replace("390626", "390625");
    let report = gilt::check(&faulty, false);
    assert_eq!(report.status, "failed");
    assert_eq!(report.diagnostics[0].code, "postcondition");
}

#[test]
fn floats_do_not_inherit_integer_operations_or_payloads() {
    for source in [
        "fn bad(x: f32) -> f32 { x % 1.0 }",
        "fn bad(x: f32) -> Option<float32> { Some(x) }",
        "fn bad(x: u8) -> f32 { convert<f32>(x) }",
    ] {
        let report = gilt::examples(source);
        assert_eq!(report.diagnostics[0].code, "unsupported", "{source}");
    }
}

#[test]
fn each_operation_rounds_to_binary32_before_the_next() {
    for (expression, bits) in [
        ("16777216.0 + 1.0", 0x4b800000),
        ("16777220.0 - 1.0", 0x4b800002),
        ("4097.0 * 4097.0", 0x4b801000),
        ("1.0 / 3.0", 0x3eaaaaab),
        ("16777216.0 + 1.0 - 16777216.0", 0),
        ("16777220.0 - 1.0 - 16777220.0", 0),
        ("4097.0 * 4097.0 - 16785408.0", 0),
        ("1.0 / 3.0 - 0.33333334", 0),
        ("1e-45 + 1e-45", 2),
        ("1.17549435e-38 - 1e-45", 0x007fffff),
        ("1.17549435e-38 * 0.5", 0x00400000),
        ("4.2038954e-45 / 2.0", 2),
        ("-0.0 + -0.0", 0x80000000),
        ("-0.0 - 0.0", 0x80000000),
        ("0.0 * -1.0", 0x80000000),
        ("-1e-45 / 2.0", 0x80000000),
        ("-(1.0 - 1.0)", 0x80000000),
        ("1.0 / 0.0", 0x7f800000),
        ("1.0 / -0.0", 0xff800000),
        ("3.4e38 * 2.0", 0x7f800000),
    ] {
        let source = format!("fn sample() -> f32 {{ {expression} }}");
        let mut program = syntax::parse(&source).unwrap();
        engine::typecheck(&mut program).unwrap();
        let actual =
            engine::execute(&program.functions[0], &mut engine::Env::new(), &program).unwrap();
        assert_eq!(actual, engine::Value::F32(bits), "{expression}");
    }
}

#[test]
fn a_contract_detects_reassociation_across_a_rounded_sum() {
    let source = "fn delta(x: f32) -> f32
        ensures result == (x + 1.0) - x;
        { (x + 1.0) - x }
        test halfway { delta(16777216.0) == 0.0 }";
    assert_eq!(gilt::examples(source).status, "passed");
    let faulty = source.replace("{ (x + 1.0) - x }", "{ (x - x) + 1.0 }");
    let report = gilt::examples(&faulty);
    assert_eq!(report.status, "failed");
    assert_eq!(report.diagnostics[0].code, "postcondition");
}

#[test]
fn classify_readings_and_compare_unordered_values() {
    let source = "fn read(x: f32) -> f32 { x }
        fn ratio(x: f32, y: f32) -> f32
            ensures result.is_nan == (x / y).is_nan;
        { x / y }
        fn unordered(x: f32, y: f32) -> bool {
            x != y && !(x == y || x < y || x <= y || x > y || x >= y)
        }
        test nan {
            ratio(0.0, -0.0).is_nan && !ratio(0.0, 0.0).is_finite &&
            !ratio(0.0, 0.0).is_infinite &&
            unordered(ratio(0.0, 0.0), ratio(0.0, 0.0)) &&
            unordered(1.0, ratio(0.0, 0.0)) && unordered(ratio(0.0, 0.0), 1.0)
        }
        test infinity {
            ratio(1.0, 0.0).is_infinite && ratio(1.0, -0.0).is_infinite &&
            !ratio(1.0, -0.0).is_finite && !ratio(1.0, 0.0).is_nan &&
            ratio(1.0, -0.0) < -3.4e38 && ratio(1.0, 0.0) > 3.4e38 &&
            (ratio(1.0, 0.0) + ratio(1.0, -0.0)).is_nan
        }
        test finite {
            read(1e-45).is_finite && !read(0.0).is_infinite && !read(-0.0).is_nan &&
            read(-0.0) == 0.0 && read(-0.0) <= 0.0 && read(-0.0) >= 0.0 &&
            -read(1.0) < 0.0
        }";
    let double = source.replace("f32", "f64");
    for text in [
        source,
        &syntax::format(source).unwrap(),
        &double,
        &syntax::format(&double).unwrap(),
    ] {
        let report = gilt::examples(text);
        assert_eq!(report.status, "passed", "{report:?}");
        assert_eq!(report.tests_passed, 3);
    }
}

#[test]
fn float_errors_name_the_operands_or_available_tests() {
    for (expression, span, expected) in [
        ("x + 1", "x + 1", ["f32", "int"]),
        ("x.is_inf", "is_inf", ["f32", "is_infinite"]),
        ("(1.0 / 0.0).is_nan", "(1.0 / 0.0)", ["precision", "f32"]),
    ] {
        let source = format!("fn bad(x: f32) -> bool {{ {expression} }}");
        let report = gilt::examples(&source);
        let d = &report.diagnostics[0];
        assert_eq!(d.code, "type");
        assert_eq!(&source[d.start..d.end], span);
        assert!(expected.iter().all(|s| d.message.contains(s)), "{d:?}");
    }
}

#[test]
fn decimal_errors_use_the_original_literal_span() {
    for (source, literal, message) in [
        ("test bad { 1.0 == 1e0 }", "1.0", "precision"),
        ("fn bad() -> bool { 1.0 }", "1.0", "precision"),
        ("fn bad() -> f32 { -3.5e+38 }", "-3.5e+38", "overflows"),
        (
            "fn bad() -> f64 { -1.8e+308 }",
            "-1.8e+308",
            "overflows `f64`",
        ),
        ("fn bad() -> f32 { 1e- }", "1e-", "invalid"),
        ("fn bad() -> f32 { 1 }", "1", "f32"),
    ] {
        let report = gilt::examples(source);
        assert_eq!(report.status, "failed");
        let d = &report.diagnostics[0];
        assert_eq!(&source[d.start..d.end], literal);
        assert!(d.message.contains(message), "{d:?}");
    }
}

#[test]
fn decimal_and_boolean_comparisons_flag_both_operands() {
    for comparison in ["1.0 == true", "true == 1.0"] {
        let source = format!("test bad {{ {comparison} }}");
        let report = gilt::examples(&source);
        assert_eq!(report.status, "failed");
        let d = &report.diagnostics[0];
        assert_eq!(d.code, "type");
        assert_eq!(&source[d.start..d.end], comparison);
        assert!(d.message.contains("incompatible"), "{d:?}");
        assert!(d.message.contains("`decimal`") && d.message.contains("`bool`"));
    }
}

#[test]
fn samples_cannot_certify_the_full_f32_domain() {
    let source = "fn read(x: f32) -> f32 requires x.is_finite && x == 1.0; { x + 1.0 }
        test sample { read(1e0) == 2.0 }";
    let report = gilt::check(source, true);
    assert_eq!(report.status, "failed");
    assert_eq!(report.tests_passed, 1);
    assert_eq!(report.functions[0].status, "inconclusive");
    assert_eq!(report.diagnostics[0].code, "verification-limit");
    assert!(report.diagnostics[0].message.contains("gilt samples"));
    let proof = gilt::symbolic::prove(source, None, "unused");
    assert_eq!(proof.report.diagnostics[0].code, "unsupported");
    assert!(proof.queries.is_empty());
    let mut program = syntax::parse(source).unwrap();
    engine::typecheck(&mut program).unwrap();
    assert!(gilt::native::emit(&program).unwrap_err().contains("f32"));
    assert!(gilt::llvm::emit(&program).unwrap_err().contains("f32"));
    assert!(
        gilt::web::emit(&program)
            .unwrap_err()
            .message
            .contains("f32")
    );
}

#[test]
fn formatting_only_shortens_type_names() {
    let source = "fn float32(f32: float32) -> float32 { f32 }
        fn f32(float32: Option<u8>) -> u8 {
            match float32 { None => 0, Some(f32) => f32 }
        }
        test float32 { 0.0 == float32(-0e+0) && f32(Some(3)) == 3 }";
    let (formatted, hint) = syntax::format_with_hint(source).unwrap();
    assert!(formatted.contains("fn float32(f32: f32) -> f32"));
    assert!(formatted.contains("test float32"));
    assert!(formatted.contains("Some(f32) => f32"));
    assert_eq!(syntax::format(&formatted).unwrap(), formatted);
    for text in [source, &formatted] {
        let report = gilt::examples(text);
        assert_eq!(report.status, "passed", "{report:?}");
    }
    let hint = hint.unwrap();
    assert_eq!(&source[hint.start..hint.end], "float32");
    assert!(hint.message.contains("`f32` for `float32`"));
}

#[test]
fn formatting_explains_mixed_aliases_in_either_order() {
    for (params, first, expected) in [
        ("n: uint8, x: float32", "uint8", "n: u8, x: f32"),
        ("x: float32, n: uint8", "float32", "x: f32, n: u8"),
    ] {
        let source = format!("fn read({params}) -> f32 {{ x }}");
        let (formatted, hint) = syntax::format_with_hint(&source).unwrap();
        let hint = hint.unwrap();
        assert_eq!(hint.code, "format-type");
        assert_eq!(&source[hint.start..hint.end], first);
        assert!(hint.message.contains("`u8` for `byte` and `uint8`"));
        assert!(hint.message.contains("`f32` for `float32`"));
        assert_eq!(
            formatted,
            format!("fn read({expected}) -> f32\n{{\n    x\n}}\n")
        );
        assert!(syntax::format_with_hint(&formatted).unwrap().1.is_none());
    }
}

#[test]
fn typed_calls_round_once_to_binary32() {
    for (literal, bits) in [
        ("1.000000059604644775390625", 0x3f800000),
        ("1.000000059604644775390626", 0x3f800001),
        ("1000000178813934326171875e-24", 0x3f800002),
        ("1E-45", 1),
        ("-0.0", 0x80000000),
    ] {
        let source = format!(
            "fn read(x: float32) -> f32 ensures result == x; {{ x }}
             fn sample() -> f32 ensures result == {literal}; {{
                 read(if true {{ {literal} }} else {{ 2.0 }})
             }}"
        );
        let mut program = syntax::parse(&source).unwrap();
        engine::typecheck(&mut program).unwrap();
        let actual =
            engine::execute(&program.functions[1], &mut engine::Env::new(), &program).unwrap();
        assert_eq!(actual, engine::Value::F32(bits), "{literal}");
    }
}
