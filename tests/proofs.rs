use gilt::{baseline, check, engine, symbolic, syntax};
use std::process::Command;

fn protect(source: &str) -> String {
    let mut program = syntax::parse(source).unwrap();
    engine::validate(&mut program).unwrap();
    serde_json::to_string_pretty(&baseline::snapshot(&program)).unwrap()
}

#[test]
fn baseline_preserves_contracts_but_allows_implementation_and_format_changes() {
    let original = "fn f(x: u8) -> u8 requires x < 255; ensures result == x + 1; { x + 1 }";
    let protected = protect(original);
    let refactored = "// implementation detail\nfn f(x:u8)->u8 requires (x<255); ensures (result==(x+1)); { 1 + x }";
    assert!(baseline::compare(&syntax::parse(refactored).unwrap(), &protected).is_ok());
    for mutation in [
        original.replace("ensures result == x + 1;", "ensures true;"),
        original.replace("x < 255", "x < 254"),
        original.replace("x: u8", "x: u64"),
        original.replace("fn f", "fn renamed"),
        String::new(),
        format!("{original} fn added() -> u8 {{ 0 }}"),
    ] {
        assert!(baseline::compare(&syntax::parse(&mutation).unwrap(), &protected).is_err());
    }
    let incompatible = protected.replace(baseline::SEMANTICS, "future-semantics");
    assert!(baseline::compare(&syntax::parse(original).unwrap(), &incompatible).is_err());
}

#[test]
fn baseline_failures_precede_solver_execution() {
    let source = "fn f(x: u8) -> u8 ensures result == x; { x }";
    let report = symbolic::prove(
        &source.replace("result == x", "true"),
        Some(&protect(source)),
        "/does-not-exist",
    );
    assert_eq!(report.report.status, "failed");
    assert_eq!(report.report.diagnostics[0].code, "contract-changed");
    assert!(report.queries.is_empty());
}

#[test]
fn missing_solver_never_establishes_a_proof() {
    let report = symbolic::prove(
        "fn f() -> bool ensures result; { true }",
        None,
        "/does-not-exist",
    );
    assert_eq!(report.report.status, "failed");
    assert_eq!(report.report.diagnostics[0].code, "solver");
}

#[test]
fn widths_are_inferred_without_silent_conversions() {
    let mut valid = syntax::parse("fn f(x: u64) -> u64 { if true { 18446744073709551615 } else { x } } test t { f(0) == 18446744073709551615 }").unwrap();
    engine::validate(&mut valid).unwrap();
    let mut report = gilt::Report::default();
    engine::run_tests(&valid, &mut report);
    assert_eq!(report.status, "passed");
    assert_eq!(report.tests_passed, 1);
    for invalid in [
        "fn f() -> u64 { 18446744073709551616 }",
        "fn f(x: u8, y: u64) -> u64 { x + y }",
        "fn f(x: u8) -> u64 { x }",
        "fn f(x: u64) -> bool { x == true }",
    ] {
        assert!(
            engine::validate(&mut syntax::parse(invalid).unwrap()).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn rejects_cycles_through_bodies_and_contracts() {
    for source in [
        "fn f(x: u8) -> u8 { g(x) } fn g(x: u8) -> u8 { f(x) }",
        "fn f(x: u8) -> u8 ensures g(x) == x; { x } fn g(x: u8) -> u8 ensures f(x) == x; { x }",
    ] {
        assert_eq!(check(source, false).diagnostics[0].code, "unsupported");
    }
}

#[test]
fn call_depth_limit_is_independent_of_declaration_order() {
    let mut declarations = vec!["fn f0(x: u8) -> u8 { x }".to_owned()];
    for index in 1..=66 {
        declarations.push(format!("fn f{index}(x: u8) -> u8 {{ f{}(x) }}", index - 1));
    }
    for reversed in [false, true] {
        if reversed {
            declarations.reverse();
        }
        let source = declarations.join("\n");
        assert_eq!(
            engine::validate(&mut syntax::parse(&source).unwrap())
                .unwrap_err()
                .code,
            "unsupported"
        );
    }
}

#[cfg(unix)]
#[test]
fn solver_unknown_malformed_and_nonzero_responses_fail_closed() {
    use std::{fs, os::unix::fs::PermissionsExt};
    let directory = tempfile::tempdir().unwrap();
    let solver = directory.path().join("fake-z3");
    fs::write(&solver, "#!/bin/sh\nif [ \"$1\" = \"-version\" ]; then echo 'Z3 version test'; exit 0; fi\ncat >/dev/null\n. \"$0.response\"\n").unwrap();
    fs::set_permissions(&solver, fs::Permissions::from_mode(0o700)).unwrap();
    for response in [
        "echo unknown",
        "echo sat",
        "echo sat; echo unsat; echo sat",
        "echo unknown; echo unsat",
        "echo sat; echo unknown",
        "echo garbage",
        "echo unsat; exit 1",
        "echo unsat; echo extra",
        "echo unsat >&2",
    ] {
        fs::write(solver.with_extension("response"), response).unwrap();
        for source in [
            "fn f(x: u8) -> u8 ensures result == x; { x }",
            "fn f(x: f32) -> f32 requires x.is_finite; ensures result == x; { x }",
            include_str!("fixtures/threshold64.gilt"),
            include_str!("../examples/tail.gilt"),
        ] {
            let run = symbolic::prove(source, None, solver.to_str().unwrap());
            assert_eq!(run.report.status, "failed", "{response}");
            assert_eq!(
                run.report.functions.len(),
                1,
                "{response}: {:?}",
                run.report.diagnostics
            );
            assert_eq!(run.report.functions[0].status, "inconclusive", "{response}");
        }
    }
}

#[test]
#[ignore = "requires Z3"]
fn admission_does_not_hide_undefined_preconditions() {
    let run = symbolic::prove(
        "fn f(x: u8) -> u8 requires 1 / x > 0; ensures result == x; { x }",
        None,
        &symbolic::solver_path(),
    );
    assert_eq!(run.report.status, "failed");
    assert!(run.report.functions[0].counterexample_replayed);
    assert_eq!(run.report.diagnostics[0].code, "spec-arithmetic");
}

#[test]
#[ignore = "requires Z3; CI runs with --include-ignored"]
fn proves_transfer_policy_over_full_width_inputs() {
    let source = include_str!("../examples/transfer.proof");
    let run = symbolic::prove(
        source,
        Some(include_str!("../examples/transfer.contracts.json")),
        &symbolic::solver_path(),
    );
    assert_eq!(run.report.status, "passed", "{:?}", run.report.diagnostics);
    assert_eq!(run.report.functions.len(), 4);
    assert_eq!(run.report.tests_passed, 7);
    assert_eq!(run.queries.len(), 8);
    for proof in &run.report.functions {
        assert_eq!(proof.non_vacuity, "sat");
        assert_eq!(proof.counterexample_query, "unsat");
    }
    let directory = tempfile::tempdir().unwrap();
    let evidence = directory.path().join("evidence");
    let protected = Some(include_str!("../examples/transfer.contracts.json"));
    assert!(run.save(&evidence, "different source", protected).is_err());
    assert!(!evidence.exists());
    run.save(&evidence, source, protected).unwrap();
    assert!(run.save(&evidence, source, protected).is_err());
    assert_eq!(
        run.report.source_sha256,
        baseline::hash(std::fs::read(evidence.join("source.gilt")).unwrap())
    );
    assert!(!evidence.join("source.proof").exists());
    for (name, hash) in &run.report.query_sha256 {
        let query = std::fs::read(evidence.join(name)).unwrap();
        assert_eq!(*hash, baseline::hash(query));
    }
}

#[test]
#[ignore = "requires Z3; CI runs with --include-ignored"]
fn symbolic_and_exhaustive_engines_agree_on_generated_arithmetic_corpus() {
    let solver = symbolic::solver_path();
    for constant in [0, 1, 2, 7, 255] {
        for op in ["+", "-", "*", "/", "%"] {
            let source = format!(
                "fn f(x: u8) -> u8 ensures result == x {op} {constant}; {{ x {op} {constant} }}"
            );
            let finite = check(&source, false);
            let symbolic = symbolic::prove(&source, None, &solver);
            assert_eq!(
                finite.status, symbolic.report.status,
                "{source}: {:?}",
                symbolic.report.diagnostics
            );
            if symbolic.report.status == "failed" {
                assert!(symbolic.report.functions[0].counterexample_replayed);
            }
        }
    }
    for source in [
        "fn f(x: u8) -> u8 requires x < 255; ensures result > x; { x + 1 }",
        "fn f(x: u8) -> u8 ensures result >= x; { if x < 255 { x + 1 } else { x } }",
        "fn f(x: u8) -> bool ensures result; { x == 0 || 255 / x > 0 }",
        "fn f(x: u8) -> u8 requires false; { x }",
        "fn f(x: u8) -> u8 requires 1 / x > 0; { x }",
        "fn f(x: u8, b: bool) -> u8 ensures result == if b { x } else { 0 }; { if b { x } else { 0 } }",
        "fn id(x: u8) -> u8 requires x < 255; ensures result == x; { x } fn f(x: u8) -> u8 { id(x) }",
    ] {
        let finite = check(source, false);
        let symbolic = symbolic::prove(source, None, &solver);
        assert_eq!(
            finite.status, symbolic.report.status,
            "{source}: {:?}",
            symbolic.report.diagnostics
        );
    }
}

#[test]
#[ignore = "requires Z3; CI runs with --include-ignored"]
fn specification_integer_semantics_match_for_negative_division_and_remainder() {
    let source = "fn f(x: u8) -> u8 ensures (0 - x) / 2 == 0 - (x / 2); ensures (0 - x) % (0 - 2) == 0 - (x % 2); ensures x == 0 || (0 - x) / x == 0 - 1; ensures result < 18446744073709551615 * 18446744073709551615; { x }";
    assert_eq!(check(source, false).status, "passed");
    let run = symbolic::prove(source, None, &symbolic::solver_path());
    assert_eq!(run.report.status, "passed", "{:?}", run.report.diagnostics);
}

#[test]
#[ignore = "requires Z3; CI runs with --include-ignored"]
fn full_width_overflow_and_specification_call_ranges_produce_replayed_counterexamples() {
    let solver = symbolic::solver_path();
    for (source, expected) in [
        (
            "fn f(x: u64) -> u64 ensures result == x; { x + 1 - 1 }",
            "arithmetic",
        ),
        (
            "fn id(x: u8) -> u8 { x } fn f(x: u8) -> u8 ensures id(x + 1) == x + 1; { x }",
            "argument-range",
        ),
        (
            "fn f(x: u64) -> u64 ensures result == x; { 0 }",
            "postcondition",
        ),
    ] {
        let run = symbolic::prove(source, None, &solver);
        assert_eq!(run.report.status, "failed");
        assert!(
            run.report
                .functions
                .iter()
                .any(|p| p.counterexample_replayed)
        );
        assert!(
            run.report.diagnostics.iter().any(|d| d.code == expected),
            "{:?}",
            run.report.diagnostics
        );
    }
}

#[test]
#[ignore = "requires Z3; CI runs with --include-ignored"]
fn cli_baselines_are_verified_and_cannot_be_overwritten() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("contracts.json");
    let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .args(["baseline", "examples/transfer.proof", "--out"])
        .arg(&path)
        .arg("--json")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let saved = std::fs::read(&path).unwrap();
    let again = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .args(["baseline", "examples/transfer.proof", "--out"])
        .arg(&path)
        .output()
        .unwrap();
    assert_eq!(again.status.code(), Some(2));
    assert_eq!(std::fs::read(&path).unwrap(), saved);
    let failed = directory.path().join("must-not-exist.json");
    let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .args(["baseline", "examples/broken.proof", "--out"])
        .arg(&failed)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(!failed.exists());
}
