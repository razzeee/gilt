use gilt::{engine, syntax};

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
        "fn bad(x: f32) -> f32 { x + 1.0 }",
        "fn bad(x: f32) -> f32 { -x }",
        "fn bad(x: f32) -> Option<float32> { Some(x) }",
        "fn bad(x: u8) -> f32 { convert<f32>(x) }",
    ] {
        let report = gilt::examples(source);
        assert_eq!(report.diagnostics[0].code, "unsupported", "{source}");
    }
}

#[test]
fn decimal_errors_use_the_original_literal_span() {
    for (source, literal, message) in [
        ("test bad { 1.0 == 1e0 }", "1.0", "precision"),
        ("fn bad() -> bool { 1.0 }", "1.0", "precision"),
        ("fn bad() -> f32 { -3.5e+38 }", "-3.5e+38", "overflows"),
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
    let source = "fn read(x: f32) -> f32 requires x == 1.0; { x }
        test sample { read(1e0) == 1.0 }";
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
