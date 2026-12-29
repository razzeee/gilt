use gilt::{
    engine::{self, Env, Value},
    symbolic::{Verifier, prove, solver_path},
    syntax,
};

#[test]
fn result_contract_calls_cannot_hide_a_failed_slice() {
    check_failed_slice(r#"fn bad() -> string ensures valid(result); { "a".slice(1, 1) }"#);
}

#[test]
fn nested_contract_calls_cannot_hide_a_failed_argument() {
    for contract in ["requires valid(s);", "ensures valid(s);"] {
        for caller in [
            r#"fn bad() -> bool ensures result; { take("a".slice(1, 1)) }"#,
            r#"fn bad() -> bool requires take("a".slice(1, 1)); ensures result; { true }"#,
            r#"fn bad() -> bool ensures result; ensures take("a".slice(1, 1)); { true }"#,
        ] {
            check_failed_slice(&format!(
                "fn take(s: string) -> bool {contract} ensures result; {{ true }} {caller}"
            ));
        }
    }
}

fn check_failed_slice(functions: &str) {
    let source = &format!(
        "fn valid(s: string) -> bool ensures result && s.scalar_count <= s.utf8_bytes; {{ true }}
        {functions}"
    );
    let mut program = syntax::parse(source).unwrap();
    engine::typecheck(&mut program).unwrap();
    let bad = program.functions.last().unwrap();
    let error = engine::execute_if_admitted(bad, &Env::new(), &program).unwrap_err();
    assert_eq!(error.code, "slice-bounds");
    assert_eq!(&source[error.start..error.end], r#""a".slice(1, 1)"#);
    for mut verifier in [
        Verifier::new(&solver_path()),
        Verifier::modular(&solver_path()),
    ] {
        let failure = verifier.prove(source, None).report;
        assert_eq!(failure.status, "failed", "{source}: {failure:?}");
        let proof = failure.functions.last().unwrap();
        assert_eq!(proof.counterexample_query, "sat", "{failure:?}");
        assert!(proof.counterexample_replayed, "{failure:?}");
        let diagnostic = &failure.diagnostics[0];
        assert_eq!(diagnostic.code, error.code);
        assert_eq!((diagnostic.start, diagnostic.end), (error.start, error.end));
        let safe = source.replace("slice(1, 1)", "slice(0, 1)");
        let run = verifier.prove(&safe, None);
        assert_eq!(run.report.status, "passed", "{:?}", run.report);
    }
}

#[test]
fn match_selects_the_byte_length_and_prefix_of_the_same_arm() {
    let source = r#"
        enum Side { Left, Right }
        fn label(side: Side) -> string
            ensures result.utf8_bytes == (if side == Left { 5 } else { 3 });
            ensures result.slice(0, 1).utf8_bytes == (if side == Left { 4 } else { 1 });
        { match side { Right => "aé", Left => "😀a" } }
    "#;
    for mut verifier in [
        Verifier::new(&solver_path()),
        Verifier::modular(&solver_path()),
    ] {
        let run = verifier.prove(source, None);
        assert_eq!(run.report.status, "passed", "{:?}", run.report);
        let broken = source.replace("😀a", "a😀");
        let failure = verifier.prove(&broken, None).report;
        assert!(failure.functions[0].counterexample_replayed, "{failure:?}");
    }
}

#[test]
fn overlapping_and_nested_slices_agree_on_the_shared_scalar() {
    let source = r#"
        fn middle(s: string) -> string
            requires s.scalar_count == 3;
            ensures result.utf8_bytes == s.slice(0, 2).slice(1, 1).utf8_bytes;
            ensures s.slice(0, 2).utf8_bytes + s.slice(1, 2).utf8_bytes
                == s.utf8_bytes + result.utf8_bytes;
        { s.slice(1, 2).slice(0, 1) }
    "#;
    for mut verifier in [
        Verifier::new(&solver_path()),
        Verifier::modular(&solver_path()),
    ] {
        let run = verifier.prove(source, None);
        assert_eq!(run.report.status, "passed", "{:?}", run.report);
        let broken = source.replace(".slice(0, 1)", ".slice(1, 1)");
        let failure = verifier.prove(&broken, None).report;
        assert!(failure.functions[0].counterexample_replayed, "{failure:?}");
    }
}

#[test]
fn oversized_string_witness_leaves_arithmetic_failure_inconclusive() {
    let source = r#"
        fn subtract(s: string) -> u64
            requires s.utf8_bytes == 1048577;
        { s.utf8_bytes - 1048578 }
    "#;
    for mut verifier in [
        Verifier::new(&solver_path()),
        Verifier::modular(&solver_path()),
    ] {
        let report = verifier.prove(source, None).report;
        assert_eq!(report.status, "failed", "{report:?}");
        let proof = &report.functions[0];
        assert_eq!(proof.counterexample_query, "sat");
        assert_eq!(proof.status, "inconclusive");
        assert!(!proof.counterexample_replayed);
        let error = &report.diagnostics[0];
        assert_eq!(error.code, "proof-inconclusive");
        assert!(error.message.contains("1 MiB replay limit"));
        assert!(error.counterexample.is_none());
    }
}

#[test]
fn guarded_label_slices_preserve_scalar_and_byte_limits() {
    let source = r#"
        fn label(s: string, start: u64, n: u64) -> string
            requires s.utf8_bytes <= 32 && start + n <= s.scalar_count;
            ensures result.scalar_count == n && result.utf8_bytes <= 32;
            ensures n <= result.utf8_bytes && result.utf8_bytes <= 4 * n;
        { s.slice(start, n) }
        fn sample() -> u64 ensures result == 6; { ("a😀" + "é").slice(1, 2).utf8_bytes }
    "#;
    for mut verifier in [
        Verifier::new(&solver_path()),
        Verifier::modular(&solver_path()),
    ] {
        let run = verifier.prove(source, None);
        assert_eq!(run.report.status, "passed", "{:?}", run.report);
        assert!(run.report.trust.iter().any(|s| s.contains("memory")));
    }
}

#[test]
fn removing_the_scalar_guard_replays_the_admitted_label_at_the_slice() {
    let source = r#"
        fn label(s: string) -> string
            requires s.scalar_count == 2 && s.utf8_bytes == 5;
            requires s.slice(0, 1).utf8_bytes == 4;
        { if s.scalar_count >= 3 { s.slice(1, 2) } else { "" } }
    "#;
    let broken = source.replace(
        r#"if s.scalar_count >= 3 { s.slice(1, 2) } else { "" }"#,
        "s.slice(1, 2)",
    );
    let mut program = syntax::parse(source).unwrap();
    engine::typecheck(&mut program).unwrap();
    let review = serde_json::to_string(&gilt::baseline::snapshot(&program)).unwrap();
    for mut verifier in [
        Verifier::new(&solver_path()),
        Verifier::modular(&solver_path()),
    ] {
        let run = verifier.prove(source, Some(&review));
        assert_eq!(run.report.status, "passed", "{:?}", run.report);
        let failure = verifier.prove(&broken, Some(&review)).report;
        assert!(failure.functions[0].counterexample_replayed, "{failure:?}");
        let error = &failure.diagnostics[0];
        assert_eq!(error.code, "slice-bounds");
        assert_eq!(&broken[error.start..error.end], "s.slice(1, 2)");
        assert!(error.message.contains("1..3"));
        let inputs = error.counterexample.as_ref().unwrap();
        assert!(engine::admitted(&program.functions[0], inputs, &program).unwrap());
        let Value::String(label) = &inputs["s"] else {
            panic!()
        };
        assert_eq!(label.len(), 5);
        assert_eq!(label.chars().count(), 2);
        assert_eq!(label.chars().next().unwrap().len_utf8(), 4);
    }
}

#[test]
fn reviewed_byte_limit_rejects_a_unit_change_and_rechecks_edited_bodies() {
    let source = "fn size(s: string) -> u64 requires s.utf8_bytes <= 4; ensures result == s.utf8_bytes; { s.utf8_bytes }";
    let mut program = syntax::parse(source).unwrap();
    engine::typecheck(&mut program).unwrap();
    let review = serde_json::to_string(&gilt::baseline::snapshot(&program)).unwrap();
    let mut verifier = Verifier::new(&solver_path());
    let first = verifier.prove(source, Some(&review));
    assert_eq!(first.report.status, "passed", "{:?}", first.report);
    let change = source.replacen("utf8_bytes", "scalar_count", 1);
    let rejected = verifier.prove(&change, Some(&review));
    assert_eq!(rejected.report.diagnostics[0].code, "contract-changed");
    let edited = source.replace("{ s.utf8_bytes }", "{ s.scalar_count }");
    for candidate in [&edited, &format!("\n{edited}")] {
        let reused = verifier.prove(candidate, Some(&review)).report;
        let clean = prove(candidate, Some(&review), &solver_path()).report;
        assert!(reused.cache_hits > 0);
        assert!(reused.functions[0].counterexample_replayed);
        assert_eq!(reused.query_sha256, clean.query_sha256);
        assert_eq!(reused.source_sha256, gilt::baseline::hash(candidate));
        assert_eq!(
            serde_json::to_value(reused.diagnostics).unwrap(),
            serde_json::to_value(clean.diagnostics).unwrap()
        );
    }
}

#[test]
fn modular_admission_uses_concrete_string_lengths_and_consistent_prefixes() {
    let source = r#"
        fn size(s: string) -> u64 { s.utf8_bytes }
        fn bad(s: string) -> bool
            requires s.scalar_count == 2 && size(s) == 5;
            requires s.slice(0, 1).utf8_bytes == 4 && s.slice(1, 1).utf8_bytes == 4;
        { true }
    "#;
    let run = Verifier::modular(&solver_path()).prove(source, None);
    assert_eq!(
        run.report.diagnostics[0].code, "vacuous-contract",
        "{:?}",
        run.report
    );
}

#[test]
fn overflowing_slice_bounds_replay_even_when_the_label_is_empty() {
    let source = "fn bad(s: string) -> string requires s.scalar_count == 0; { s.slice(18446744073709551615, 1) }";
    let run = prove(source, None, &solver_path());
    assert!(run.report.functions[0].counterexample_replayed);
    let error = &run.report.diagnostics[0];
    assert_eq!(error.code, "slice-bounds");
    assert!(error.message.contains("overflows"));
}

#[test]
fn joined_labels_slice_whole_scalars_and_keep_their_inputs() {
    let source = r#"
        fn label(a: string, b: string) -> string
            ensures a == "x😀" && b == "é\0" && result == "😀é";
        { (a + b).slice(1, 2) }
        test joined { label("x😀", "é\0") == "😀é" }
        test terminal { "😀é".slice(2, 0) == "" && "".slice(0, 0) == "" }
        test exact { ("" + "e\u{301}\0").slice(1, 2) == "\u{301}\0" }
    "#;
    for text in [source.to_owned(), syntax::format(source).unwrap()] {
        let report = gilt::examples(&text);
        assert_eq!(report.tests_passed, 3, "{report:?}");
    }
}

#[test]
fn invalid_scalar_slices_fail_at_the_slice_without_clipping() {
    for (bounds, message) in [
        ("18446744073709551615, 1", "overflow"),
        ("1, 2", "out of bounds"),
        ("3, 0", "out of bounds"),
    ] {
        let slice = format!(r#""😀é".slice({bounds})"#);
        let source = format!(r#"test invalid {{ {slice} == "é" }}"#);
        let report = gilt::examples(&source);
        assert_eq!(report.tests_passed, 0);
        let error = &report.diagnostics[0];
        assert_eq!(error.code, "slice-bounds");
        assert!(error.message.contains(message), "{error:?}");
        assert_eq!(&source[error.start..error.end], slice);
    }
}

#[test]
fn slice_bounds_require_u64_and_a_string_receiver() {
    for body in [
        r#""é".slice(n, 1)"#,
        r#""é".slice(0, false)"#,
        r#""é".slice(0, 18446744073709551616)"#,
        "n.slice(0, 0)",
        r#""é" + n"#,
    ] {
        let source = format!("fn bad(n: u32) -> string {{ {body} }}");
        assert_eq!(
            gilt::examples(&source).diagnostics[0].code,
            "type",
            "{body}"
        );
    }
}

#[test]
fn numeric_results_do_not_hide_strings_from_export() {
    for body in [
        r#""😀".scalar_count"#,
        r#"("λ" + "😀").slice(1, 1).utf8_bytes"#,
    ] {
        let source = format!("fn measure() -> u64 {{ {body} }}");
        let mut program = syntax::parse(&source).unwrap();
        engine::typecheck(&mut program).unwrap();
        assert!(
            gilt::native::emit(&program)
                .unwrap_err()
                .contains("`string`")
        );
        for emit in [gilt::web::emit, gilt::web::emit_runtime] {
            assert_eq!(emit(&program).unwrap_err().code, "unsupported");
        }
    }
}

#[test]
fn exhaustive_inputs_share_the_string_budget_with_their_preconditions() {
    let source = format!(
        r#"
        fn chunk() -> string {{ "{}" }}
        fn label() -> string
            requires (chunk() + chunk()).utf8_bytes == 614400;
        {{ chunk() + chunk() }}
        "#,
        "x".repeat(300 * 1024)
    );
    let report = gilt::check(&source, false);
    let label = &report.functions[1];
    assert_eq!(label.admitted_inputs, 1);
    assert_eq!(label.status, "inconclusive");
    let error = &report.diagnostics[0];
    assert_eq!(error.code, "execution-limit");
    assert_eq!(error.start, source.rfind("chunk() + chunk()").unwrap());
}

#[test]
fn exhausted_postconditions_leave_no_string_result() {
    let source = r#"
        fn label(a: string) -> string
            ensures result.slice(0, 1) == "x";
        { a + a }
    "#;
    let mut program = syntax::parse(source).unwrap();
    engine::typecheck(&mut program).unwrap();
    let mut env = Env::from([("a".into(), Value::String("x".repeat(512 * 1024)))]);
    let error = engine::execute(&program.functions[0], &mut env, &program).unwrap_err();
    assert_eq!(error.code, "execution-limit");
    assert_eq!(&source[error.start..error.end], "result.slice(0, 1)");
    assert!(!env.contains_key("result"));
}

#[test]
fn slice_remains_a_function_parameter_and_field_name() {
    let source = r#"
        record Label { slice: u64 }
        fn slice(slice: Label) -> string { "x😀".slice(slice.slice, 1) }
        test field { slice(Label { slice: 1 }) == "😀" }
    "#;
    for text in [source.to_owned(), syntax::format(source).unwrap()] {
        let report = gilt::examples(&text);
        assert_eq!(report.tests_passed, 1, "{report:?}");
    }
}

#[test]
fn string_results_share_a_byte_budget_across_calls() {
    let source = r#"
        fn join(a: string) -> string { a + a }
        fn copy(a: string, n: u64) -> string { join(a).slice(0, n) }
    "#;
    let mut program = syntax::parse(source).unwrap();
    engine::typecheck(&mut program).unwrap();
    let run = |size, count: u64| {
        let mut env = Env::from([
            ("a".into(), Value::String("😀".repeat(size))),
            ("n".into(), Value::Number(count.into())),
        ]);
        let result = engine::execute(&program.functions[1], &mut env, &program);
        if result.is_err() {
            assert!(!env.contains_key("result"));
        }
        result
    };
    for (size, count, span) in [(131_073, 0, "a + a"), (131_072, 1, "join(a).slice(0, n)")] {
        let error = run(size, count).unwrap_err();
        assert_eq!(error.code, "execution-limit");
        assert_eq!(&source[error.start..error.end], span);
    }
    assert_eq!(run(131_072, 0).unwrap(), Value::String(String::new()));
    assert_eq!(run(131_071, 2).unwrap(), Value::String("😀😀".into()));
}

#[test]
fn labels_count_unicode_scalars_and_utf8_bytes() {
    let source = r#"
        fn scalars(s: string) -> u64 ensures result == s.scalar_count; { s.scalar_count }
        fn bytes(s: string) -> u64 ensures result == s.utf8_bytes; { s.utf8_bytes }
        test empty { "" == "" && scalars("") == 0 && bytes("") == 0 }
        test emoji { scalars("😀") == 1 && bytes("\u{1f600}") == 4 }
        test accents {
            "é" != "e\u{301}" && scalars("é") == 1 && bytes("é") == 2 &&
            scalars("e\u{301}") == 2 && bytes("e\u{301}") == 3
        }
        test zero {
            "温\0😀" != "温\0😁" && scalars("温\0😀") == 3 && bytes("温\0😀") == 8
        }
        test boundaries {
            "\u{7f}\u{80}\u{7ff}\u{800}\u{d7ff}\u{e000}\u{ffff}\u{10000}\u{10ffff}".utf8_bytes == 25
        }
    "#;
    for text in [source.to_owned(), syntax::format(source).unwrap()] {
        let report = gilt::examples(&text);
        assert_eq!(report.tests_passed, 5, "{report:?}");
    }
}

#[test]
fn string_measurements_preserve_record_fields_and_reject_narrow_results() {
    let source = r#"
        record Label { scalar_count: bool, utf8_bytes: u8 }
        fn valid(x: Label) -> bool { x.scalar_count && x.utf8_bytes == 7 }
        test fields { valid(Label { scalar_count: true, utf8_bytes: 7 }) }
    "#;
    let report = gilt::examples(source);
    assert_eq!(report.tests_passed, 1, "{report:?}");
    for field in ["scalar_count", "utf8_bytes"] {
        let source = format!(r#"fn narrow() -> u32 {{ "😀".{field} }}"#);
        let report = gilt::examples(&source);
        let error = &report.diagnostics[0];
        assert_eq!(error.code, "type");
        assert!(error.message.contains("u64"), "{error:?}");
        assert_eq!(&source[error.start..error.end], format!(r#""😀".{field}"#));
    }
}

#[test]
fn invalid_label_measurements_report_the_original_byte_range() {
    for (prefix, invalid, suffix, code) in [
        (r#""😀"."#, "length", "", "type"),
        (r#""😀"#, r"\u{d800}", r#"".scalar_count"#, "syntax"),
        (r#""😀"#, r"\u{110000}", r#"".utf8_bytes"#, "syntax"),
        (r#""😀"#, r"\u{1f60", r#"".utf8_bytes"#, "syntax"),
    ] {
        let prefix = format!("fn measure() -> u64 {{ {prefix}");
        let report = gilt::examples(&format!("{prefix}{invalid}{suffix} }}"));
        let error = &report.diagnostics[0];
        assert_eq!(error.code, code);
        assert_eq!(error.start, prefix.len());
        assert_eq!(error.end, prefix.len() + invalid.len());
    }
}

#[test]
fn pure_strings_preserve_scalars_across_calls_and_branches() {
    let source = r#"
        fn string(string: string) -> string ensures result == string; { string }
        fn label(flag: bool) -> string {
            string(if flag { "λ\u{1f600}e\u{301}\"\\\t\n\r\0" } else { "" })
        }
        test string { label(false) == "" && string("é\"//") != "e\u{301}\"//" }
    "#;
    for text in [source.to_owned(), syntax::format(source).unwrap()] {
        let report = gilt::examples(&text);
        assert_eq!(report.tests_passed, 1, "{report:?}");
        let mut program = syntax::parse(&text).unwrap();
        engine::typecheck(&mut program).unwrap();
        let mut env = Env::from([("flag".into(), Value::Bool(true))]);
        let value = engine::execute(&program.functions[1], &mut env, &program).unwrap();
        assert_eq!(
            serde_json::to_value(value).unwrap(),
            "λ😀e\u{301}\"\\\t\n\r\0"
        );
    }
}

#[test]
fn string_contracts_reject_wrong_arguments_and_results() {
    for (contract, body, code, span) in [
        (
            r#"requires x == "é";"#,
            "x",
            "precondition",
            r#"label("e\u{301}")"#,
        ),
        (
            "ensures result == x;",
            r#""é""#,
            "postcondition",
            "result == x",
        ),
    ] {
        let source = format!(
            r#"fn label(x: string) -> string {contract} {{ {body} }}
               test wrong {{ label("e\u{{301}}") != "" }}"#
        );
        let report = gilt::examples(&source);
        assert_eq!(report.status, "failed", "{report:?}");
        let error = &report.diagnostics[0];
        assert_eq!(error.code, code, "{error:?}");
        assert_eq!(&source[error.start..error.end], span);
    }
}

#[test]
fn string_names_keep_their_declared_meanings() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("names.proof");
    for source in [
        "record string { value: bool }
         fn keep(x: string) -> string { x }
         test keep { keep(string { value: true }).value }",
        "enum string { On, Off }
         fn keep(x: string) -> string { x }
         test keep { keep(On) == On }",
        r#"fn id<string>(x: string) -> string { x }
           fn text(x: string) -> string { x }
           test keep { id<bool>(true) && text("λ") == "λ" }"#,
        "fn string(x: Option<bool>) -> bool {
             match x { Some(string) => string, None => false }
         }
         test string { string(Some(true)) && !string(None) }",
    ] {
        for text in [source.to_owned(), syntax::format(source).unwrap()] {
            let report = gilt::examples(&text);
            assert_eq!(report.tests_passed, 1, "{text}: {report:?}");
        }
        std::fs::write(&path, source).unwrap();
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_gilt"))
            .args(["--cli-version", "2", "test"])
            .arg(&path)
            .output()
            .unwrap();
        assert!(output.status.success(), "{source}: {output:?}");
    }
}

#[test]
fn native_export_rejects_strings_even_in_boolean_expressions() {
    for source in [
        "fn label(x: string) -> string { x }",
        r#"fn same() -> bool { "a" == "b" }"#,
    ] {
        let mut program = syntax::parse(source).unwrap();
        engine::typecheck(&mut program).unwrap();
        let error = gilt::native::emit(&program).unwrap_err();
        assert!(error.contains("`string`"), "{error}");
    }
}

#[test]
fn malformed_strings_point_to_the_original_bytes() {
    for escape in [
        r"\q",
        r"\λ",
        r"\u{}",
        r"\u{xx}",
        r"\u{d800}",
        r"\u{dfff}",
        r"\u{110000}",
    ] {
        let source = format!(r#"fn label() -> string {{ "😀{escape}" }}"#);
        let error = syntax::parse(&source).unwrap_err();
        assert_eq!(error.code, "syntax");
        assert_eq!(&source[error.start..error.end], escape);
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad.gilt");
    let prefix = "fn label() -> string { \"😀";
    std::fs::write(&path, [prefix.as_bytes(), b"\xff\" }"].concat()).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_gilt"))
        .arg("samples")
        .arg(&path)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let error = &report["diagnostics"][0];
    assert_eq!(error["start"], prefix.len());
    assert_eq!(error["end"], prefix.len() + 1);
    assert!(error["message"].as_str().unwrap().contains("UTF-8"));
    assert_eq!(report["evidence_kind"], "examples-only");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_gilt"))
        .args(["--cli-version", "2", "test"])
        .arg(path)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(report["results"].as_array().unwrap().iter().any(|r| {
        r["diagnostic"]["start"] == prefix.len() && r["diagnostic"]["end"] == prefix.len() + 1
    }));
}

#[test]
fn malformed_utf8_stops_proof_build_and_lint_at_the_invalid_sequence() {
    let dir = tempfile::tempdir().unwrap();
    let prefix = "fn label() -> string {\n  \"😀";
    let bytes = [prefix.as_bytes(), b"\xf0\x9f"].concat();
    std::fs::write(dir.path().join("bad.gilt"), &bytes).unwrap();
    std::fs::write(dir.path().join("review.json"), "{}").unwrap();
    for args in [
        "prove bad.gilt --json",
        "baseline bad.gilt --out snapshot --json",
        "build bad.gilt --baseline review.json --target wasm --out app",
        "lint bad.gilt --deny-comments --json",
        "lint bad.gilt --deny-implementation-comments --json",
    ] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir.path())
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{args}: {output:?}");
        let report: serde_json::Value =
            serde_json::from_slice(&output.stdout).unwrap_or_else(|_| panic!("{args}: {output:?}"));
        let error = &report["diagnostics"][0];
        assert_eq!(error["code"], "syntax", "{report}");
        assert_eq!(error["start"], prefix.len());
        assert_eq!(error["end"], bytes.len());
        assert!(error["message"].as_str().unwrap().contains("UTF-8"));
        if !args.starts_with("lint") {
            assert_eq!(report["source_sha256"], gilt::baseline::hash(&bytes));
            assert_eq!(report["solver_queries"], 0);
        }
    }
    assert!(!dir.path().join("snapshot").exists());
    assert!(!dir.path().join("app").exists());
}

#[test]
fn malformed_change_inputs_never_publish_or_prove() {
    let dir = tempfile::tempdir().unwrap();
    let bad = b"fn f() { \"\xf0\x9f";
    let good = b"fn f() -> bool { true }";
    std::fs::write(dir.path().join("bad.gilt"), bad).unwrap();
    std::fs::write(dir.path().join("ok.gilt"), good).unwrap();
    std::fs::write(dir.path().join("review.json"), "{}").unwrap();
    for (args, base) in [
        ("chunk bad.gilt ok.gilt", bad.as_slice()),
        ("chunk ok.gilt bad.gilt", good.as_slice()),
        ("merge bad.gilt missing.chunk", bad.as_slice()),
    ] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir.path())
            .args(args.split_whitespace())
            .args(["--baseline", "review.json", "--out", "result", "--json"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{args}: {output:?}");
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["base_sha256"], gilt::baseline::hash(base));
        assert_eq!(report["status"], "failed");
        assert_eq!(report["diagnostics"][0]["start"], 10);
        assert_eq!(report["diagnostics"][0]["end"], 12);
        assert!(report["proofs"].as_array().unwrap().is_empty());
        assert!(!dir.path().join("result").exists());
    }
}

#[test]
fn malformed_review_inputs_keep_the_file_and_byte_range() {
    let dir = tempfile::tempdir().unwrap();
    let prefix = "fn f() -> string {\n  \"λ";
    std::fs::write(
        dir.path().join("bad.proof"),
        [prefix.as_bytes(), b"\xff"].concat(),
    )
    .unwrap();
    std::fs::write(dir.path().join("ok.gilt"), "fn f() -> bool { true }").unwrap();
    std::fs::write(dir.path().join("review.json"), "{}").unwrap();
    for args in [
        "contract-quality bad.proof --json",
        "native-check bad.proof --out app",
        "preview bad.proof --function f --baseline review.json --expect stale --body true --json",
        "contract-alternatives bad.proof --examples ok.gilt --json",
        "contract-alternatives ok.gilt --examples bad.proof --json",
        "contract-compare ok.gilt bad.proof --function f --json",
        "audit bad.proof",
        "obligation bad.proof --function f --baseline review.json --generate proof --json",
        "validate-translation bad.proof app",
        "--cli-version 2 test ok.gilt --examples bad.proof --json",
    ] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir.path())
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{args}: {output:?}");
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        let error = if args.starts_with("--cli-version") {
            let row = report["results"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["phase"] == "diagnostic")
                .unwrap();
            assert_eq!(row["id"], "bad.proof");
            &row["diagnostic"]
        } else if args.starts_with("obligation") {
            &report["diagnostic"]
        } else if args.starts_with("contract-compare") {
            assert_eq!(report["revision"], "new");
            &report["diagnostic"]
        } else {
            &report["diagnostics"][0]
        };
        if args.starts_with("contract-alternatives") {
            assert_eq!(
                error["source"],
                if args.contains("--examples bad") {
                    "examples"
                } else {
                    "review"
                }
            );
        }
        assert_eq!(error["code"], "syntax", "{args}: {report}");
        assert_eq!(error["start"], prefix.len());
        assert_eq!(error["end"], prefix.len() + 1);
    }
    assert!(!dir.path().join("app").exists());
}

#[test]
fn strings_do_not_use_integer_operations_or_tagged_payloads() {
    let source = r#"fn compare() -> bool { "a" < "b" }"#;
    let error = &gilt::examples(source).diagnostics[0];
    assert_eq!(error.code, "type");
    assert!(error.message.contains("string"));
    for source in [
        r#"fn bad() -> string { 1 }"#,
        r#"fn bad() -> string { if true { "a" } else { false } }"#,
        r#"fn bad() -> Option<string> { None }"#,
    ] {
        assert_eq!(gilt::examples(source).status, "failed");
    }
}

#[test]
fn unrestricted_strings_leave_exhaustive_verification_incomplete() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("labels.proof");
    let source = r#"fn label(string: string) -> string requires string == "λ"; { string }"#;
    std::fs::write(&path, source).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_gilt"))
        .arg("exhaustive")
        .arg(path)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(3));
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["status"], "incomplete");
    let error = report["results"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|r| r.get("diagnostic"))
        .unwrap();
    assert_eq!(error["code"], "verification-limit");
    assert!(error["message"].as_str().unwrap().contains("unbounded"));
    let mut program = syntax::parse(source).unwrap();
    engine::typecheck(&mut program).unwrap();
    assert_eq!(gilt::web::emit(&program).unwrap_err().code, "unsupported");
    let proof = gilt::symbolic::prove(source, None, "unused");
    assert_eq!(proof.report.diagnostics[0].code, "unsupported");
    let error = &proof.report.diagnostics[0];
    assert!(error.message.contains("content"));
    assert_eq!(&source[error.start..error.end], r#"string == "λ""#);
}
