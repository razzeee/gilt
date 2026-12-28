const INVENTORY: &str = "
record Item { count: u8 }
enum Failure { Missing(Item), Full(Item) }
record Reply { outcome: Option<Result<Item, Failure>> }
fn wrap(x: Result<Item, Failure>) -> Reply { Reply { outcome: Some(x) } }
fn count(r: Reply) -> u8 {
    match r.outcome {
        None => 0,
        Some(x) => match x {
            Ok(item) => item.count,
            Err(e) => match e { Missing(old) => old.count, Full(old) => 255 }
        }
    }
}
test success { count(wrap(Ok(Item { count: 4 }))) == 4 }
test failure { count(wrap(Err(Missing(Item { count: 7 })))) == 7 }
";

#[test]
fn nested_inventory_round_trips() {
    let formatted = gilt::syntax::format(INVENTORY).unwrap();
    assert_eq!(gilt::syntax::format(&formatted).unwrap(), formatted);
    for source in [INVENTORY, &formatted] {
        let report = gilt::examples(source);
        assert_eq!(report.tests_passed, 2, "{:?}", report.diagnostics);
    }
}

#[test]
fn equality_checks_every_field_and_the_active_case() {
    let source = format!("{INVENTORY}
        fn same(a: Failure, b: Failure) -> bool {{ a == b }}
        test equal {{ wrap(Ok(Item {{ count: 2 }})) == Reply {{ outcome: Some(Ok(Item {{ count: 2 }})) }} }}
        test field {{ wrap(Ok(Item {{ count: 2 }})) != wrap(Ok(Item {{ count: 3 }})) }}
        test tag {{ !same(Missing(Item {{ count: 7 }}), Full(Item {{ count: 7 }})) }}
        test absent {{ wrap(Ok(Item {{ count: 0 }})).outcome != None }}
        test nested {{ wrap(Err(Missing(Item {{ count: 7 }}))).outcome == Some(Err(Missing(Item {{ count: 7 }}))) }}
    ");
    let report = gilt::examples(&source);
    assert_eq!(report.tests_passed, 7, "{:?}", report.diagnostics);
    let bad = source.replace("!= None", "== None");
    assert_eq!(gilt::examples(&bad).status, "failed");
}

#[test]
fn incompatible_layouts_and_ordering_are_rejected() {
    for expr in ["a == b", "a < a", "x != y", "x >= x", "x == Some(b)"] {
        let source = format!(
            "record A {{ n: u8 }} record B {{ n: u8 }}
            fn compare(a: A, b: B, x: Option<A>, y: Option<B>) -> bool {{ {expr} }}"
        );
        let report = gilt::examples(&source);
        assert_eq!(report.status, "failed", "{expr}");
        let d = &report.diagnostics[0];
        assert_eq!(d.code, "type", "{d:?}");
        assert!(expr.contains(&source[d.start..d.end]), "{d:?}");
    }
}

#[test]
fn nested_builtins_keep_their_types_and_stay_out_of_scalar_exports() {
    let source = "fn echo(x: Result<Option<bool>,u8>) -> Result<Option<bool>, u8> { x }
        test inner { echo(Ok(None)) != Ok(Some(false)) }
        test outer { echo(Ok(None)) != Err(0) }
        test absent { echo(Ok(None)) == Ok(None) }";
    let report = gilt::examples(source);
    assert_eq!(report.tests_passed, 3, "{:?}", report.diagnostics);
    let mut program = gilt::syntax::parse(source).unwrap();
    gilt::engine::validate(&mut program).unwrap();
    let d = program.require_builtin_types("export").unwrap_err();
    assert_eq!(&source[d.start..d.end], "Result<Option<bool>,u8>");
    assert!(gilt::native::emit(&program).is_err());
    assert_eq!(
        gilt::symbolic::prove(source, None, "unused")
            .report
            .diagnostics[0]
            .code,
        "unsupported"
    );
}

#[test]
fn cycles_name_the_declarations_even_through_wrappers() {
    for (source, chain) in [
        ("record Item { next: Item }", "Item -> Item"),
        ("enum Tree { Leaf, Branch(Option<Tree>) }", "Tree -> Tree"),
        (
            "record Root { tree: Option<Tree> } enum Tree { Branch(Option<Tree>) }",
            "Tree -> Tree",
        ),
        (
            "record A { b: Result<u8, B> } enum B { Wrap(C) } record C { a: Option<A> }",
            "A -> B -> C -> A",
        ),
    ] {
        let report = gilt::examples(source);
        assert_eq!(report.status, "failed", "{source}");
        let d = &report.diagnostics[0];
        assert!(d.message.contains(chain), "{d:?}");
        assert_eq!(
            &source[d.start..d.end],
            chain.split_whitespace().next().unwrap()
        );
    }
}
