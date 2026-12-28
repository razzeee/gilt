const LOOKUP: &str = include_str!("../examples/inventory-lookup.gilt");

#[test]
fn lookup_preserves_the_item_type_and_absence() {
    let report = gilt::examples(LOOKUP);
    assert_eq!(report.tests_passed, 4, "{:?}", report.diagnostics);
}

#[test]
fn formatting_preserves_templates_and_explicit_arguments() {
    let formatted = gilt::syntax::format(LOOKUP).unwrap();
    assert!(formatted.contains("fn lookup<T>("), "{formatted}");
    assert_eq!(gilt::syntax::format(&formatted).unwrap(), formatted);
    assert_eq!(gilt::examples(&formatted).tests_passed, 4);
}

#[test]
fn type_arguments_distinguish_identical_layouts_and_empty_cases() {
    let source = "
        record A { n: u8 }
        record B { n: u8 }
        record Key<T> { id: u8 }
        enum Reply<T, E> { Value(T), Error(E), Missing }
        fn miss<T>(k: Key<T>) -> Reply<T, u8> { Missing }
        test mismatch { miss<A>(Key<A> { id: 1 }) == miss<B>(Key<B> { id: 1 }) }
    ";
    for bad in [source.to_owned(), source.replace("miss<B>", "miss<A>")] {
        let report = gilt::examples(&bad);
        assert_eq!(report.status, "failed");
        let d = &report.diagnostics[0];
        assert!(d.message.contains("A") && d.message.contains("B"), "{d:?}");
    }
}

#[test]
fn generic_functions_do_not_enter_scalar_exports() {
    let source = "fn identity<T>(x: T) -> T { x } test scalar { identity<u8>(1) == 1 }";
    assert_eq!(gilt::examples(source).tests_passed, 1);
    let program = gilt::syntax::parse(source).unwrap();
    assert!(program.require_builtin_types("export").is_err());
    for source in [
        source,
        "fn identity<T>(x: T) -> T { x } fn regular() -> bool { true }",
    ] {
        let run = gilt::symbolic::prove(source, None, "unused");
        assert_eq!(run.report.diagnostics[0].code, "unsupported");
    }
}

#[test]
fn calls_need_explicit_arguments_and_bodies_must_work_for_every_item() {
    for (source, span) in [
        (LOOKUP.replace("lookup<Item>", "lookup"), "lookup"),
        (LOOKUP.replace("lookup<Item>", "lookup<_>"), "lookup"),
        (
            "record Item { count: u8 }
          fn count<T>(value: T) -> u8 { value.count }
          test one { count<Item>(Item { count: 1 }) == 1 }"
                .into(),
            "count",
        ),
        ("fn double<T>(x: T) -> T { x + x }".into(), "x + x"),
        (
            "fn same<T>(x: T) -> bool { x == x } test scalar { same<u8>(0) }".into(),
            "x == x",
        ),
        (
            "fn same<T>(x: Option<T>) -> bool { x == x }".into(),
            "x == x",
        ),
    ] {
        let report = gilt::examples(&source);
        assert_eq!(report.status, "failed", "{source}");
        let d = &report.diagnostics[0];
        assert_eq!(&source[d.start..d.end], span, "{d:?}");
    }
}
