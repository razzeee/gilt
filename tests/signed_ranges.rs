use gilt::{engine, syntax};

#[test]
fn signed_i16_visits_negative_inputs_before_zero_and_positive_inputs() {
    let source = "fn read(x: int16) -> i16 ensures result == x; { x }";
    let report = gilt::check(source, false);
    assert_eq!(report.status, "passed", "{report:?}");
    assert_eq!(report.functions[0].total_inputs, 65536);
    assert_eq!(report.functions[0].admitted_inputs, 65536);
    for (first, count) in [(-32768, 1), (-1, 32768), (0, 32769), (32767, 65536)] {
        let faulty = source.replace(
            "{ x }",
            &format!("{{ if x >= {first} {{ x - 1 }} else {{ x }} }}"),
        );
        let report = gilt::check(&faulty, false);
        assert_eq!(report.functions[0].admitted_inputs, count);
        assert_eq!(
            report.diagnostics[0].counterexample.as_ref().unwrap()["x"],
            engine::Value::Number(first.into())
        );
    }
}

#[test]
fn signed_literals_fit_exactly_at_both_endpoints() {
    for (bits, min, max) in [
        (16, -32768_i128, 32767_i128),
        (32, -2147483648, 2147483647),
        (64, -9223372036854775808, 9223372036854775807),
    ] {
        for ty in [format!("i{bits}"), format!("int{bits}")] {
            for value in [min, min + 1, max - 1, max] {
                let source = format!("fn endpoint() -> {ty} {{ {value} }}");
                let mut program = syntax::parse(&source).unwrap();
                engine::typecheck(&mut program).unwrap();
                let result =
                    engine::execute(&program.functions[0], &mut engine::Env::new(), &program);
                assert_eq!(result.unwrap(), engine::Value::Number(value.into()));
                let formatted = syntax::format(&source).unwrap();
                assert!(formatted.starts_with(&format!("fn endpoint() -> i{bits}\n")));
                assert_eq!(syntax::format(&formatted).unwrap(), formatted);
            }
            for value in [min - 1, max + 1] {
                let source = format!("fn bad() -> {ty} {{ if true {{ 0 }} else {{ {value} }} }}");
                let report = gilt::examples(&source);
                let error = &report.diagnostics[0];
                assert_eq!(error.code, "type");
                assert_eq!(&source[error.start..error.end], value.to_string());
                assert!(error.message.contains(&format!("{min}..={max}")));
            }
        }
    }
}
