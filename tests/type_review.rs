use gilt::{baseline, syntax};

#[test]
fn runtime_review_rejects_an_increased_array_bound() {
    let reviewed = include_str!("../examples/array_fill.gilt");
    let larger = reviewed.replace("values[256]", "values[257]");
    let error = gilt::runtime::verify_against(&larger, reviewed).unwrap_err();
    assert_eq!(error.code, "contract-changed");
    assert_eq!(&larger[error.start..error.end], "257");
}

#[test]
fn legacy_reviews_keep_the_same_json() {
    let source = include_str!("../examples/transfer.proof");
    let expected = include_str!("../examples/transfer.contracts.json");
    let program = syntax::parse(source).unwrap();
    assert_eq!(
        serde_json::to_string_pretty(&baseline::snapshot(&program)).unwrap(),
        expected.trim_end()
    );
    baseline::compare(&program, expected).unwrap();
    let aliases = syntax::parse(&source.replace("u64", "uint64")).unwrap();
    baseline::compare(&aliases, expected).unwrap();
}

#[test]
fn generic_type_names_do_not_capture_formatted_scalars() {
    for width in [16, 32] {
        for declaration in [
            "record uN<T> { value: T }",
            "enum uN<T> { Empty, Value(T) }",
        ] {
            let source = format!(
                "{declaration}
                 fn f(x: uintN) -> uintN {{ x }}
                 fn wrap(x: uN<uintN>) -> uN<uintN> {{ x }}
                 fn nested(x: Option<uN<bool>>) -> Result<uintN, Option<uN<bool>>> {{ Err(x) }}"
            )
            .replace('N', &width.to_string());
            syntax::parse(&source).unwrap();
            let formatted = syntax::format(&source).unwrap();
            assert!(
                formatted.contains(&format!("fn f(x: uint{width}) -> uint{width}")),
                "{formatted}"
            );
            syntax::parse(&formatted).unwrap();
            assert_eq!(syntax::format(&formatted).unwrap(), formatted);
        }
    }
}

#[test]
fn unused_shadowing_declarations_preserve_legacy_scalar_reviews() {
    let review = r#"{"schema_version":1,"semantics":"proof-pure-unsigned-v2","functions":{
        "f":{"parameters":[["x","u16"]],"returns":"u16","requires":[],"ensures":[]},
        "g":{"parameters":[["x","u16"]],"returns":"u16","requires":[],"ensures":[],
             "layouts":{"u16":{"record":["v: bool"]}}}
    }}"#;
    let program = syntax::parse(
        "record u16 { v: bool }
        fn f(x: uint16) -> uint16 { x }
        fn g(x: u16) -> u16 { x }",
    )
    .unwrap();
    baseline::compare(&program, review).unwrap();
}

#[test]
fn reviewed_scalars_stay_distinct_from_reachable_named_types() {
    for width in [16, 32] {
        for declaration in ["record uN { v: bool }", "enum uN { A, B }"] {
            let source = format!(
                "{declaration} record Pair {{ a: uN, b: uintN }}
                 fn f(a: uN, b: uintN) -> bool {{ true }}
                 fn tagged(a: Option<uN>, b: Option<uintN>) -> bool {{ true }}
                 fn g(p: Pair) -> bool {{ true }}"
            )
            .replace('N', &width.to_string());
            let program = syntax::parse(&source).unwrap();
            for snapshot in [
                baseline::snapshot(&program),
                baseline::pinned_snapshot(&program).unwrap(),
            ] {
                let review = serde_json::to_string(&snapshot).unwrap();
                baseline::compare(&program, &review).unwrap();
                for offset in source.match_indices("uint").map(|(i, _)| i) {
                    let mut edited = source.clone();
                    edited.replace_range(offset..offset + 4, "u");
                    let error =
                        baseline::compare(&syntax::parse(&edited).unwrap(), &review).unwrap_err();
                    assert_eq!(error.code, "contract-changed");
                }
            }
        }
    }
}

#[test]
fn reviewed_matches_survive_typechecking_and_reject_a_changed_bound() {
    let source = "enum Stock { Missing, Available(u8) }
        fn valid(s: Stock) -> bool
        ensures result == match s { Available(n) => n <= 10, Missing => false };
        { match s { Available(n) => n <= 10, Missing => false } }";
    let review =
        serde_json::to_string(&baseline::snapshot(&syntax::parse(source).unwrap())).unwrap();
    let mut typed = syntax::parse(source).unwrap();
    gilt::engine::typecheck(&mut typed).unwrap();
    baseline::compare(&typed, &review).unwrap();
    let changed = source.replacen("10", "11", 1);
    let error = baseline::compare(&syntax::parse(&changed).unwrap(), &review).unwrap_err();
    assert_eq!(error.code, "contract-changed");
    assert!(changed[error.start..error.end].contains("11"));
}

#[test]
fn nested_cases_and_phantom_arguments_are_part_of_the_public_type() {
    let source = "record Item { id: u8 }
        record Part { id: u8 }
        record Key<T> { slot: u8 }
        enum Reply { Missing, Found(Key<Item>) }
        fn inspect(r: Option<Reply>) -> Option<Reply> { r }";
    let review =
        serde_json::to_string(&baseline::snapshot(&syntax::parse(source).unwrap())).unwrap();
    for (from, to, detail) in [
        (
            "Missing, Found(Key<Item>)",
            "Found(Key<Item>), Missing",
            "Missing",
        ),
        ("Missing", "Absent", "Absent"),
        ("Key<Item>", "Key<Part>", "Key<Part>"),
        ("Item { id: u8", "Item { id: u64", "id"),
    ] {
        let edited = syntax::parse(&source.replace(from, to)).unwrap();
        let error = baseline::compare(&edited, &review).unwrap_err();
        assert_eq!(error.code, "contract-changed");
        assert!(
            error.message.contains("inspect") && error.message.contains(detail),
            "{error:?}"
        );
    }
}

#[test]
fn nominal_results_need_review_even_with_identical_fields() {
    let source = "record Item { id: u8 } record Part { id: u8 }
        fn make() -> Item { Item { id: 1 } }";
    let review =
        serde_json::to_string(&baseline::snapshot(&syntax::parse(source).unwrap())).unwrap();
    let replacement = source.replace("-> Item { Item", "-> Part { Part");
    let error = baseline::compare(&syntax::parse(&replacement).unwrap(), &review).unwrap_err();
    assert_eq!(error.code, "contract-changed");
    for detail in ["make", "Item", "Part"] {
        assert!(error.message.contains(detail), "{error:?}");
    }
}

#[test]
fn transfer_review_pins_the_ordered_balance_fields() {
    let source = include_str!("../examples/transfer_result.gilt");
    let program = syntax::parse(source).unwrap();
    for snapshot in [
        baseline::snapshot(&program),
        baseline::pinned_snapshot(&program).unwrap(),
    ] {
        let review = serde_json::to_string(&snapshot).unwrap();
        assert_eq!(snapshot.functions["transfer"].returns, "TransferResult");
        let edited = source.replace("sender - amount", "sender - (amount + 0)");
        baseline::compare(&syntax::parse(&edited).unwrap(), &review).unwrap();
        let swapped = source.replace(
            "sender: u64,\n    recipient: u64",
            "recipient: u64,\n    sender: u64",
        );
        let error = baseline::compare(&syntax::parse(&swapped).unwrap(), &review).unwrap_err();
        assert_eq!(error.code, "contract-changed");
        assert!(error.message.contains("TransferResult"), "{error:?}");
        assert!(error.message.contains("sender"), "{error:?}");
        assert_eq!(&swapped[error.start..error.end], "recipient");
    }
}
