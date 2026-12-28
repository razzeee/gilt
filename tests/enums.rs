const INVENTORY: &str = include_str!("../examples/inventory-error.gilt");

#[test]
fn named_enums_cannot_use_the_two_case_proof_or_native_abi() {
    let quality = gilt::symbolic::quality::analyze(INVENTORY, "unused");
    assert!(matches!(quality, Err(d) if d.code == "unsupported"));
    let proof = gilt::symbolic::prove(INVENTORY, None, "unused");
    assert_eq!(proof.report.diagnostics[0].code, "unsupported");
    assert!(
        proof.report.diagnostics[0]
            .message
            .contains("InventoryError")
    );
    let mut program = gilt::syntax::parse(INVENTORY).unwrap();
    gilt::engine::validate(&mut program).unwrap();
    assert!(
        gilt::native::emit(&program)
            .unwrap_err()
            .contains("InventoryError")
    );
}

#[test]
fn same_named_cases_are_scoped_by_the_expected_enum() {
    let source = "enum A { Value(bool) } enum B { Value(bool) }
        fn a() -> A { Value(true) }
        fn b(x:B) -> bool { match (x) { Value(y) => y } }
        test ok { b(Value(true)) }";
    assert_eq!(gilt::check(source, true).status, "passed");
    for bad in ["b(a())", "b(Value(1))", "b(Value)", "b(Value(true, false))"] {
        assert_eq!(
            gilt::examples(&source.replace("b(Value(true))", bad)).status,
            "failed"
        );
    }
}

#[test]
fn formatted_enums_check_every_payload_of_each_case() {
    let formatted = gilt::syntax::format(INVENTORY).unwrap();
    assert!(formatted.contains("enum InventoryError"));
    assert_eq!(gilt::syntax::format(&formatted).unwrap(), formatted);
    let report = gilt::check(&formatted, true);
    assert_eq!(report.status, "passed", "{:?}", report.diagnostics);
    assert_eq!(report.functions[0].admitted_inputs, 513);
    let faulty = INVENTORY.replace("-> u8", "-> u8 ensures result < 2;");
    let report = gilt::check(&faulty, false);
    let d = serde_json::to_value(&report.diagnostics[0]).unwrap();
    assert_eq!(
        d["counterexample"]["error"],
        serde_json::json!({"case":"Overflow", "payload":0})
    );
}

#[test]
fn match_inventory_errors_by_case_and_evaluate_only_the_selected_arm() {
    let report = gilt::examples(INVENTORY);
    assert_eq!(report.status, "passed", "{:?}", report.diagnostics);
    assert_eq!(report.tests_passed, 2);
    let bad = INVENTORY.replace("Underflow(0)", "Overflow(0)");
    assert_eq!(gilt::examples(&bad).diagnostics[0].code, "arithmetic");
}

#[test]
fn match_errors_name_the_case_and_point_at_the_bad_arm() {
    for (source, message, span) in [
        (
            INVENTORY.replace("Missing,", "Missing, Locked,"),
            "missing `Locked`",
            "error",
        ),
        (
            INVENTORY.replace("Missing => 0", "Missing => 0, Overflow(k) => k"),
            "duplicate arm `Overflow`",
            "Overflow",
        ),
        (
            INVENTORY.replace("Missing =>", "Unknown =>"),
            "impossible arm `Unknown`",
            "Unknown",
        ),
        (
            INVENTORY.replace("Missing =>", "Missing(n) =>"),
            "`Missing` takes no payload",
            "Missing",
        ),
        (
            INVENTORY.replace("Underflow(n) =>", "Underflow =>"),
            "`Underflow` requires a payload",
            "Underflow",
        ),
    ] {
        let report = gilt::examples(&source);
        let d = &report.diagnostics[0];
        assert!(d.message.contains(message), "{d:?}");
        assert_eq!(&source[d.start..d.end], span);
        if message.starts_with("duplicate") {
            assert_eq!(d.start, source.find("Overflow(k)").unwrap());
        }
    }
}
