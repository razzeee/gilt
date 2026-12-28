const SOURCE: &str = include_str!("../examples/inventory_item.gilt");
const TRANSFER: &str = include_str!("../examples/transfer_result.gilt");

#[test]
fn identical_final_balances_can_have_different_transfer_decisions() {
    let report = gilt::examples(TRANSFER);
    assert_eq!(report.status, "passed", "{:?}", report.diagnostics);
    assert_eq!(report.tests_passed, 3);
    assert_eq!(gilt::syntax::format(TRANSFER).unwrap(), TRANSFER);
    for (field, wrong) in [
        ("accepted: true", "accepted: false"),
        ("accepted: false", "accepted: true"),
        ("sender - amount", "sender"),
        ("recipient + amount", "recipient"),
        ("recipient: 55", "recipient: 50"),
    ] {
        let mutant = TRANSFER.replacen(field, wrong, 1);
        assert_eq!(gilt::examples(&mutant).status, "failed", "{field}");
    }
}

#[test]
fn invalid_transfer_results_point_to_the_offending_use() {
    let missing = "TransferResult { sender: 70, recipient: 50 }";
    for (body, span, message) in [
        (missing, missing, "missing field `accepted`"),
        (
            "TransferResult { sender: 70, recipient: 50, sender: 50, accepted: true }",
            "sender",
            "duplicate field `sender`",
        ),
        (
            "TransferResult { sender: 70, recipient: 50, valid: true }",
            "valid",
            "unknown field `valid`",
        ),
        (
            "TransferResult { sender: 70, recipient: 50, accepted: 1 }",
            "1",
            "TransferResult.accepted",
        ),
        ("other", "other", "TransferResult"),
    ] {
        let source = format!(
            "record Receipt {{ sender: u64, recipient: u64, accepted: bool }}
             {TRANSFER}
             fn invalid(other: Receipt) -> TransferResult {{ {body} }}"
        );
        let report = gilt::examples(&source);
        assert_eq!(report.status, "failed", "{body}");
        let d = &report.diagnostics[0];
        assert_eq!(&source[d.start..d.end], span, "{d:?}");
        assert_eq!(d.start, source.rfind(span).unwrap(), "{d:?}");
        assert!(d.message.contains(message), "{d:?}");
    }
}

#[test]
fn records_and_enums_share_the_type_namespace() {
    let source = "enum Action { Clear, Keep } record Item { count: u8 }
        fn apply(action: Action, item: Item) -> Item {
            match action { Clear => Item { count: 0, ..item }, Keep => item }
        }
        test reset { apply(Clear, Item { count: 3 }).count == 0 }";
    let formatted = gilt::syntax::format(source).unwrap();
    for text in [source, &formatted] {
        let report = gilt::examples(text);
        assert_eq!(report.tests_passed, 1, "{:?}", report.diagnostics);
        let bad = text.replace("Action", "Item");
        assert!(
            gilt::examples(&bad).diagnostics[0]
                .message
                .contains("duplicate type")
        );
    }
}

#[test]
fn named_construction_and_update_preserve_the_original() {
    let report = gilt::examples(SOURCE);
    assert_eq!(report.tests_passed, 1, "{:?}", report.diagnostics);
    assert_eq!(report.status, "passed");
    assert_eq!(gilt::syntax::format(SOURCE).unwrap(), SOURCE);
    let mutant = SOURCE.replace("item.count + 1", "item.count + 2");
    assert_eq!(gilt::examples(&mutant).status, "failed");
}

#[test]
fn project_type_check_and_example_execution_accept_records() {
    let dir = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir.path())
            .args(args)
            .output()
            .unwrap()
    };
    assert!(run(&["init"]).status.success());
    let path = dir.path().join("src/main.gilt");
    for (source, success) in [
        (SOURCE.to_owned(), true),
        (SOURCE.replace("item.count", "item.missing"), false),
    ] {
        std::fs::write(&path, source).unwrap();
        for cmd in ["check", "test"] {
            let result = run(&[cmd, "--jsonl"]);
            assert_eq!(result.status.success(), success, "{result:?}");
            for line in String::from_utf8(result.stdout).unwrap().lines() {
                serde_json::from_str::<serde_json::Value>(line).unwrap();
            }
        }
    }
}

fn inventory_report(command: &str, success: bool) -> serde_json::Value {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_gilt"))
        .args([command, "examples/inventory_item.gilt", "--json"])
        .output()
        .unwrap();
    assert_eq!(output.status.success(), success, "{command}");
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn inventory_examples_pass_but_the_domain_exceeds_the_exhaustive_limit() {
    let report = inventory_report("samples", true);
    assert_eq!(report["evidence_kind"], "examples-only");
    assert_eq!(report["tests_passed"], 1);
    let report = inventory_report("check", false);
    assert_eq!(report["diagnostics"][0]["code"], "verification-limit");
}

#[test]
#[ignore = "requires Z3"]
fn restock_overflows_at_the_largest_count() {
    let report = inventory_report("prove", false);
    let diagnostic = &report["diagnostics"][0];
    assert_eq!(diagnostic["code"], "arithmetic");
    assert_eq!(diagnostic["counterexample"]["item"]["fields"]["count"], 255);
}

#[test]
fn invalid_fields_and_nominal_mismatches_point_to_the_use() {
    let declarations = "record Item { count: u8, valid: bool }
        record Order { count: u8, valid: bool }
        fn read(x: Item) -> u8 { x.count }";
    for (body, span, message) in [
        (
            "Item { count: 1, count: 2, valid: true }",
            "count",
            "duplicate",
        ),
        ("Item { count: 1 }", "Item { count: 1 }", "valid"),
        ("Item { count: 1, ok: true }", "ok", "unknown"),
        ("Item { count: false, valid: true }", "false", "count"),
        ("Item { count: 256, valid: true }", "256", "u8"),
        (
            "Item { count: order.valid, ..item }",
            "order.valid",
            "count",
        ),
        ("Item { count: 1, ..order }", "order", "Order"),
        ("Item { count: read(order), ..item }", "order", "Item"),
        ("Item { count: item.other, ..item }", "other", "unknown"),
        ("order", "order", "Item"),
    ] {
        let source =
            format!("{declarations} fn make(item: Item, order: Order) -> Item {{ {body} }}");
        let report = gilt::examples(&source);
        assert_eq!(report.status, "failed", "{body}");
        let d = &report.diagnostics[0];
        assert_eq!(&source[d.start..d.end], span, "{d:?}");
        assert_eq!(d.start, source.rfind(span).unwrap(), "{d:?}");
        assert!(d.message.contains(message), "{d:?}");
    }
    let duplicate = "record Item { count: u8, count: bool }";
    let d = &gilt::examples(duplicate).diagnostics[0];
    assert_eq!(d.start, duplicate.rfind("count").unwrap());
}
