use gilt::{baseline, symbolic, syntax};

const NEXT: &str = "fn next(x: u8) -> u8 requires x < 255; ensures result == x + 1;";

#[test]
fn omitted_bodies_survive_formatting_and_explicit_replacement() {
    let source = format!("{NEXT}\nfn last() -> u8 ensures result == next(254);");
    let formatted = syntax::format(&source).unwrap();
    assert!(!formatted.contains('{'));
    assert_eq!(syntax::format(&formatted).unwrap(), formatted);
    let parsed = syntax::parse(&formatted).unwrap();
    let trusted = serde_json::to_string(&baseline::pinned_snapshot(&parsed).unwrap()).unwrap();
    let explicit = formatted.replace(";\n\nfn", ";\n{ x + 1 }\n\nfn");
    let program = syntax::parse(&explicit).unwrap();
    assert!(!program.functions[0].derived_body());
    baseline::compare(&program, &trusted).unwrap();
}

#[test]
fn omitted_bodies_require_a_definition() {
    for clause in [
        "result >= x",
        "x == result",
        "result == (if x == 0 { result } else { x })",
        "result == x && true",
        "result == x; decreases x",
    ] {
        let source = format!("fn f(x: u8) -> u8 ensures {clause};");
        assert!(syntax::parse(&source).is_err(), "{source}");
    }
}

#[test]
#[ignore = "requires Z3"]
fn execution_bounds_and_other_clauses_still_apply() {
    let solver = symbolic::solver_path();
    let mut verifier = symbolic::Verifier::new(&solver);
    for (source, valid) in [
        (format!("{NEXT} ensures result > x;"), true),
        (NEXT.replace("requires x < 255;", ""), false),
        (format!("{NEXT} ensures result < 255;"), false),
        (format!("{NEXT} {{ x }}"), false),
    ] {
        let report = verifier.prove(&source, None).report;
        assert_eq!(report.diagnostics.is_empty(), valid, "{source}");
        if !valid {
            assert!(report.diagnostics[0].counterexample.is_some(), "{source}");
        }
    }
}
