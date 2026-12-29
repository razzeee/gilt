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
fn shadowed_conversion_accepts_the_original_review() {
    let source =
        "record u16 { v: bool } fn f(x: u8) -> u8 ensures convert<uint16>(x) <= 255; { x }";
    let review = r#"{"schema_version":1,"semantics":"proof-pure-unsigned-v2","functions":{
        "f":{"parameters":[["x","u8"]],"returns":"u8","requires":[],
             "ensures":["(convert<uint16>(x) <= 255)"]}}}"#;
    baseline::compare(&syntax::parse(source).unwrap(), review).unwrap();
    let changed = syntax::parse(&source.replace("uint16", "uint32")).unwrap();
    assert_eq!(
        baseline::compare(&changed, review).unwrap_err().code,
        "contract-changed"
    );
}

#[test]
fn pinned_conversion_accepts_the_original_definition() {
    let source = "record u16 { v: bool }
        fn small(x: u8) -> bool { convert<uint16>(x) <= 255 }
        fn f(x: u8) -> u8 ensures small(x); { x }";
    let review = r#"{"schema_version":2,"semantics":"proof-pure-unsigned-v2","functions":{
        "small":{"parameters":[["x","u8"]],"returns":"bool","requires":[],"ensures":[]},
        "f":{"parameters":[["x","u8"]],"returns":"u8","requires":[],"ensures":["small(x)"]}},
        "definitions":{"small":"(convert<uint16>(x) <= 255)"}}"#;
    baseline::compare(&syntax::parse(source).unwrap(), review).unwrap();
    let changed = syntax::parse(&source.replace("uint16", "uint32")).unwrap();
    assert_eq!(
        baseline::compare(&changed, review).unwrap_err().code,
        "dependency-changed"
    );
}

#[test]
fn reviewed_conversions_ignore_unrelated_type_names() {
    let original = "fn f(x: u8) -> u8 ensures convert<uint16>(x) == x; { x }";
    let review =
        serde_json::to_string(&baseline::snapshot(&syntax::parse(original).unwrap())).unwrap();
    for source in [
        original.to_owned(),
        format!("record u16 {{ v: bool }} {original}"),
    ] {
        let formatted = syntax::format(&source).unwrap();
        for candidate in [&source, &formatted] {
            baseline::compare(&syntax::parse(candidate).unwrap(), &review).unwrap();
        }
        let changed = syntax::parse(&source.replace("uint16", "uint32")).unwrap();
        assert_eq!(
            baseline::compare(&changed, &review).unwrap_err().code,
            "contract-changed"
        );
    }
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
fn type_parameters_only_shadow_in_their_own_declaration() {
    for width in [16, 32] {
        for declaration in [
            "record Box<uN> { value: uN }",
            "enum Box<uN> { Value(uN) }",
            "fn id<uN>(x: uN) -> uN { x }",
        ] {
            let source =
                format!("record uintN {{ v: bool }} {declaration} fn f(x: uN) -> uN {{ x }}")
                    .replace('N', &width.to_string());
            let formatted = syntax::format(&source).unwrap();
            assert!(
                formatted.contains(&format!("fn f(x: u{width}) -> u{width}")),
                "{formatted}"
            );
            let expected = baseline::snapshot(&syntax::parse(&source).unwrap());
            assert_eq!(
                baseline::snapshot(&syntax::parse(&formatted).unwrap()),
                expected
            );
            assert_eq!(syntax::format(&formatted).unwrap(), formatted);
        }
        let source =
            "record Box<uN> { value: uN, count: uintN } record Other<T> { value: T, count: uintN }"
                .replace('N', &width.to_string());
        let formatted = syntax::format(&source).unwrap();
        assert!(
            formatted.contains(&format!("count: uint{width},")),
            "{formatted}"
        );
        assert!(
            formatted.contains(&format!("count: u{width},")),
            "{formatted}"
        );
        assert_eq!(syntax::format(&formatted).unwrap(), formatted);
    }
}

#[test]
fn formatting_preserves_type_parameters_when_specialized_with_the_same_spelling() {
    for width in [16, 32] {
        for (declaration, usage, expected) in [
            (
                "record Box<uN> { value: uN }",
                "fn f(x: Box<uN>) -> uN { x.value }",
                "value: uN,",
            ),
            (
                "enum Box<uN> { Value(uN) }",
                "fn f(x: Box<uN>) -> uN { match x { Value(v) => v } }",
                "Value(uN)",
            ),
            (
                "fn id<uN>(x: uN) -> uN { x }",
                "fn f(x: uN) -> uN { id<uN>(x) }",
                "fn id<uN>(x: uN) -> uN",
            ),
            (
                "record Box<T> { value: T }
                 fn id<T>(x: T) -> T { x }
                 fn wrap<uN>(x: uN) -> Box<uN> { Box<uN> { value: id<uN>(x) } }",
                "fn f(x: uN) -> uN { wrap<uN>(x).value }",
                "Box<uN> { value: id<uN>(x) }",
            ),
        ] {
            let source = format!("record uintN {{ v: bool }} {declaration} {usage}")
                .replace('N', &width.to_string());
            let original = syntax::parse(&source).unwrap();
            let formatted = syntax::format(&source).unwrap();
            assert!(
                formatted.contains(&expected.replace('N', &width.to_string())),
                "{formatted}"
            );
            let reparsed = syntax::parse(&formatted).unwrap();
            assert_eq!(baseline::snapshot(&reparsed), baseline::snapshot(&original));
            assert_eq!(syntax::format(&formatted).unwrap(), formatted);
            let other = usage.replace("uN", "bool").replace("fn f", "fn other");
            syntax::parse(&format!("{formatted}{other}")).unwrap();
        }
        let invalid = "fn bad<uN>(x: uN) -> uN { 0 } fn f(x: uN) -> uN { bad<uN>(x) }"
            .replace('N', &width.to_string());
        assert!(syntax::parse(&invalid).is_err());
        let reversed = "record uN { v: bool } record Box<uintN> { value: uintN }
                        fn f(x: Box<uintN>) -> uintN { x.value }"
            .replace('N', &width.to_string());
        let formatted = syntax::format(&reversed).unwrap();
        assert_eq!(syntax::format(&formatted).unwrap(), formatted);
        syntax::parse(&format!(
            "{formatted}fn other(x: Box<bool>) -> bool {{ x.value }}"
        ))
        .unwrap();
    }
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
fn legacy_reviews_require_review_when_a_record_and_scalar_could_share_a_name() {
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
    let error = baseline::compare(&program, review).unwrap_err();
    assert_eq!(error.code, "review-required");
    assert!(error.message.contains("`g`"));
    for width in [16, 32] {
        let review = r#"{"schema_version":1,"semantics":"proof-pure-unsigned-v2","functions":{
            "f":{"parameters":[["a","uN"],["b","uN"]],"returns":"bool","requires":[],"ensures":[],
                 "layouts":{"uN":{"record":["v: bool"]}}}
        }}"#
        .replace('N', &width.to_string());
        for b in ["uN", "uintN"] {
            let source = format!("record uN {{ v: bool }} fn f(a: uN, b: {b}) -> bool {{ true }}")
                .replace('N', &width.to_string());
            let program = syntax::parse(&source).unwrap();
            let error = baseline::compare(&program, &review).unwrap_err();
            assert_eq!(error.code, "review-required");
            assert!(error.message.contains("ambiguous"));
            for snapshot in [
                baseline::snapshot(&program),
                baseline::pinned_snapshot(&program).unwrap(),
            ] {
                let current = serde_json::to_string(&snapshot).unwrap();
                baseline::compare(&program, &current).unwrap();
            }
        }
    }
}

#[test]
fn legacy_generic_arguments_can_keep_a_layout_reachable_after_a_type_change() {
    for width in [16, 32] {
        let review = r#"{"schema_version":1,"semantics":"proof-pure-unsigned-v2","functions":{
            "f":{"parameters":[["a","Key<uN>"],["b","uN"]],"returns":"bool","requires":[],"ensures":[],
                 "layouts":{"Key<uN>":{"record":["slot: bool"]},"uN":{"record":["v: bool"]}}}
        }}"#.replace('N', &width.to_string());
        let source = "record uN { v: bool } record Key<T> { slot: bool } fn f(a: Key<uN>, b: uN) -> bool { true }"
            .replace('N', &width.to_string());
        let error = baseline::compare(&syntax::parse(&source).unwrap(), &review).unwrap_err();
        assert_eq!(error.code, "review-required");
        let review = r#"{"schema_version":1,"semantics":"proof-pure-unsigned-v2","functions":{
            "f":{"parameters":[["a","Key<Option<uN>>"],["b","Option<uN>"]],"returns":"bool","requires":[],"ensures":[],
                 "layouts":{"Key<Option<uN>>":{"record":["slot: bool"]},"Option<uN>":{"enum":["None","Some(uN)"]},"uN":{"record":["v: bool"]}}}
        }}"#.replace("uN", &format!("u{width}"));
        let source = "record uN { v: bool } record Key<T> { slot: bool } fn f(a: Key<Option<uN>>, b: Option<uN>) -> bool { true }"
            .replace('N', &width.to_string());
        let error = baseline::compare(&syntax::parse(&source).unwrap(), &review).unwrap_err();
        assert_eq!(error.code, "review-required");
    }
}

#[test]
fn legacy_reviews_accept_unambiguous_scalar_and_record_uses() {
    for width in [16, 32] {
        let review = r#"{"schema_version":1,"semantics":"proof-pure-unsigned-v2","functions":{
            "f":{"parameters":[["x","uN"]],"returns":"uN","requires":[],"ensures":[]},
            "g":{"parameters":[["x","uN"]],"returns":"bool","requires":[],"ensures":[],
                 "layouts":{"uN":{"record":["v: bool"]}}}
        }}"#
        .replace('N', &width.to_string());
        let source =
            "record uN { v: bool } fn f(x: uintN) -> uintN { x } fn g(x: uN) -> bool { true }"
                .replace('N', &width.to_string());
        baseline::compare(&syntax::parse(&source).unwrap(), &review).unwrap();
    }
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
