use gilt::{check, engine::Value, lsp, syntax};
use serde_json::json;
use std::{
    io::{BufRead, Cursor, Read},
    process::Command,
};

#[test]
fn example_only_feedback_does_not_claim_universal_verification() {
    let source = "fn f(x: u64) -> u64 ensures result == x; { if x == 123 { 0 } else { x } } test small { f(0) == 0 }";
    let report = gilt::examples(source);
    assert_eq!(report.evidence_kind, "examples-only");
    assert_eq!(report.status, "passed");
    assert_eq!(report.tests_passed, 1);
    assert!(report.functions.is_empty());
}

#[test]
fn exhausts_the_complete_domain_including_boundaries() {
    let report = check(include_str!("../examples/counter.proof"), true);
    assert_eq!(report.status, "passed", "{:?}", report.diagnostics);
    assert_eq!(report.functions[0].total_inputs, 256);
    assert_eq!(report.functions[0].admitted_inputs, 255);
    assert_eq!(report.functions[1].admitted_inputs, 256);
    assert_eq!(report.tests_passed, 2);
}

#[test]
fn enumeration_carries_across_mixed_radices_and_excludes_result() {
    let report = check(
        "fn f(a:bool, x:u8, b:bool) -> bool requires a || b; ensures !result; { !a && x == 0 && b }",
        false,
    );
    assert_eq!(report.functions[0].admitted_inputs, 257);
    assert_eq!(
        json!(report.diagnostics[0].counterexample),
        json!({"a":false,"x":0,"b":true})
    );
}

#[test]
fn reports_a_concrete_overflow_counterexample() {
    let report = check(include_str!("../examples/broken.proof"), false);
    assert_eq!(report.status, "failed");
    assert_eq!(report.diagnostics[0].code, "arithmetic");
    assert_eq!(
        report.diagnostics[0].counterexample.as_ref().unwrap()["x"],
        Value::Number(255.into())
    );
}

#[test]
fn detects_memory_safe_behavioral_regressions() {
    let report = check("fn identity(x: u8) -> u8 ensures result == x; { 0 }", false);
    assert_eq!(report.diagnostics[0].code, "postcondition");
    assert_eq!(
        report.diagnostics[0].counterexample.as_ref().unwrap()["x"],
        Value::Number(1.into())
    );
}

#[test]
fn never_accepts_vacuity_or_an_incomplete_search() {
    let vacuous = check("fn f(x: u8) -> u8 requires x > 255; { x }", false);
    assert_eq!(vacuous.diagnostics[0].code, "vacuous-contract");
    let limit = check("fn f(x: u8, y: u8, z: u8) -> u8 { x }", false);
    assert_eq!(limit.status, "failed");
    assert_eq!(limit.functions[0].status, "inconclusive");
    assert_eq!(limit.diagnostics[0].code, "verification-limit");
}

#[test]
fn checks_cartesian_domains_and_boolean_inputs() {
    let report = check(
        "fn choose(x: u8, b: bool) -> u8 ensures result == if b { x } else { 0 }; { if b { x } else { 0 } }",
        false,
    );
    assert_eq!(report.status, "passed");
    assert_eq!(report.functions[0].admitted_inputs, 512);
    let report = check(
        "fn choose(x: u8, y: u8) -> u8 ensures result >= x && result >= y; { if x > y { x } else { y } }",
        false,
    );
    assert_eq!(report.status, "passed");
    assert_eq!(report.functions[0].admitted_inputs, 65_536);
}

#[test]
fn checks_types_in_unreachable_branches() {
    let report = check("fn f() -> u8 { if true { 1 } else { false } }", false);
    assert_eq!(report.diagnostics[0].code, "type");
    let report = check("fn f() -> u8 { if true { 1 } else { unknown } }", false);
    assert_eq!(report.diagnostics[0].code, "name");
}

#[test]
fn distinguishes_specification_arithmetic_from_executable_arithmetic() {
    let report = check("fn f(x: u8) -> u8 ensures result < x + 256; { x }", false);
    assert_eq!(report.status, "passed");
    let report = check(
        "fn f() -> u8 ensures result < 9223372036854775807 + 1; { 0 }",
        false,
    );
    assert_eq!(report.status, "passed");
    let report = check("fn f(x: u8) -> u8 { x - 1 }", false);
    assert_eq!(report.diagnostics[0].code, "arithmetic");
}

#[test]
fn guards_partial_operations_with_short_circuiting() {
    let report = check(
        "fn quotient(x: u8) -> u8 requires x != 0 && 255 / x > 0; ensures result > 0; { 255 / x }",
        false,
    );
    assert_eq!(report.status, "passed");
    assert_eq!(report.functions[0].admitted_inputs, 255);
    let report = check("fn f(x: u8) -> u8 { 1 / x }", false);
    assert_eq!(report.diagnostics[0].code, "arithmetic");
}

#[test]
fn tests_enforce_call_preconditions_and_assertions() {
    let report = check(
        "fn f(x: u8) -> u8 requires x < 255; { x + 1 } test bad { f(255) == 0 }",
        true,
    );
    assert_eq!(report.diagnostics[0].code, "precondition");
    assert_eq!(report.tests_passed, 0);
    let report = check("test bad { false }", true);
    assert_eq!(report.diagnostics[0].code, "test-failed");
}

#[test]
fn rejects_unsupported_recursion_and_ambiguous_names() {
    for source in [
        "fn f(x: u8) -> u8 { f(x) }",
        "fn f(x: u8, x: u8) -> u8 { x }",
        "fn f(result: u8) -> u8 { result }",
    ] {
        assert_eq!(check(source, false).status, "failed");
    }
}

#[test]
fn formatter_is_idempotent_and_preserves_observed_semantics() {
    let source = "fn f(x:u8)->u8 requires x<254; ensures result==x+2; {x+1+1} test t{f(1)==3}";
    let formatted = syntax::format(source).unwrap();
    assert_eq!(syntax::format(&formatted).unwrap(), formatted);
    assert_eq!(check(source, true).status, "passed");
    assert_eq!(check(&formatted, true).status, "passed");
    let failing = "fn f(x:u8)->u8 ensures result==x; {x+1}";
    let before = check(failing, false);
    let after = check(&syntax::format(failing).unwrap(), false);
    assert_eq!(
        before.diagnostics[0].counterexample,
        after.diagnostics[0].counterexample
    );
    assert_eq!(before.diagnostics[0].code, after.diagnostics[0].code);
    assert_eq!(
        syntax::format("// keep me\nfn f() -> u8 { 1 }")
            .unwrap_err()
            .code,
        "format-unsupported"
    );
}

#[test]
fn lsp_uses_cli_diagnostics_and_ignores_stale_versions() {
    let source = include_str!("../examples/broken.proof");
    let messages = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":"file:///test.gilt","version":2,"text":source}}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":"file:///test.gilt","version":1},"contentChanges":[{"text":""}]}}),
        json!({"jsonrpc":"2.0","id":2,"method":"textDocument/formatting","params":{"textDocument":{"uri":"file:///test.gilt"}}}),
        json!({"jsonrpc":"2.0","id":4,"method":"textDocument/documentSymbol","params":{"textDocument":{"uri":"file:///test.gilt"}}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":"file:///test.gilt","version":3},"contentChanges":[{"text":"fn wide(x: u64) -> u64 { x }"}]}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":"file:///test.gilt","version":4},"contentChanges":[{"text":"fn wide(x: u64) -> u64 { missing }"}]}}),
        json!({"jsonrpc":"2.0","id":3,"method":"shutdown"}),
        json!({"jsonrpc":"2.0","method":"exit"}),
    ];
    let mut input = Vec::new();
    for message in messages {
        let body = message.to_string();
        input.extend_from_slice(format!("Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes());
    }
    let mut output = Vec::new();
    lsp::serve(Cursor::new(input), &mut output).unwrap();
    let mut reader = Cursor::new(output);
    let mut replies = Vec::<serde_json::Value>::new();
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).unwrap() == 0 {
            break;
        }
        let len: usize = header
            .trim()
            .strip_prefix("Content-Length: ")
            .unwrap()
            .parse()
            .unwrap();
        let mut empty = String::new();
        reader.read_line(&mut empty).unwrap();
        assert_eq!(empty, "\r\n");
        let mut body = vec![0; len];
        reader.read_exact(&mut body).unwrap();
        replies.push(serde_json::from_slice(&body).unwrap());
    }
    assert_eq!(replies.len(), 7);
    assert_eq!(replies[0]["result"]["serverInfo"]["name"], "gilt");
    assert_eq!(
        replies[0]["result"]["serverInfo"]["version"],
        include_str!("../VERSION").trim_end()
    );
    assert_eq!(
        replies[0]["result"]["capabilities"]["documentSymbolProvider"],
        true
    );
    assert_eq!(replies[1]["params"]["diagnostics"], json!([]));
    assert_eq!(replies[4]["params"]["diagnostics"], json!([]));
    let diagnostic = &replies[5]["params"]["diagnostics"][0];
    assert_eq!(diagnostic["source"], "gilt");
    assert_eq!(diagnostic["severity"], 1);
    assert!(diagnostic["message"].as_str().unwrap().contains("Help:"));
    let symbol = &replies[3]["result"][0];
    assert_eq!(symbol["name"], "increment");
    assert_eq!(symbol["selectionRange"]["start"]["character"], 3);
    assert_eq!(symbol["detail"], "(x: u8) -> u8\n    ensures (result > x);");
    assert_eq!(replies[1]["params"]["version"], 2);
    assert_eq!(
        diagnostic["code"],
        check("fn wide(x: u64) -> u64 { missing }", false).diagnostics[0].code
    );
    assert!(
        replies[2]["result"][0]["newText"]
            .as_str()
            .unwrap()
            .contains("increment")
    );
    assert_eq!(
        lsp::position("// 😀\nx", 7),
        json!({"line":0,"character":5})
    );
}

#[test]
fn cli_explains_the_failing_value_and_ships_agent_guidance() {
    let run = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_gilt"))
            .args(args)
            .output()
            .unwrap()
    };
    for flag in ["--version", "-V"] {
        let version = run(&[flag]);
        assert!(version.status.success());
        assert_eq!(
            version.stdout,
            format!("gilt {}\n", include_str!("../VERSION").trim_end()).as_bytes()
        );
    }
    assert!(
        !run(&["--version", "examples/broken.proof"])
            .status
            .success()
    );
    let failure = run(&["check", "examples/broken.proof"]);
    assert_eq!(failure.status.code(), Some(1));
    let text = String::from_utf8(failure.stdout).unwrap();
    assert!(text.contains("evaluates to 256"));
    assert!(text.contains("examples/broken.proof:4:5"));
    assert!(text.contains("4 |     (x + 1)\n  |     ^^^^^^^"));
    assert!(text.contains("counterexample: {\"x\":255}"));
    let guidance = run(&["skills"]);
    assert!(guidance.status.success());
    assert_eq!(guidance.stdout, include_bytes!("../skills/gilt/SKILL.md"));
}

#[test]
fn long_lines_keep_the_counterexample_and_original_location() {
    let path = std::env::temp_dir().join(format!("long-{}.gilt", std::process::id()));
    let source = format!(
        "fn check(x: u8) -> bool {}ensures result; {{ {}x != 255 }}",
        " ".repeat(2000),
        " ".repeat(2000)
    );
    std::fs::write(&path, &source).unwrap();
    for (valid, expected) in [(false, 1), (true, 0)] {
        if valid {
            std::fs::write(&path, source.replace("x != 255", "x <= 255")).unwrap();
        }
        for json in [false, true] {
            let mut command = Command::new(env!("CARGO_BIN_EXE_gilt"));
            command.arg("prove").arg(&path);
            if json {
                command.arg("--json");
            }
            let output = command.output().unwrap();
            assert_eq!(output.status.code(), Some(expected));
            let text = String::from_utf8(output.stdout).unwrap();
            if json {
                let report: serde_json::Value = serde_json::from_str(&text).unwrap();
                if valid {
                    assert_eq!(report["status"], "passed");
                } else {
                    let error = &report["diagnostics"][0];
                    assert_eq!(error["counterexample"]["x"], 255);
                    assert_eq!(error["start"], source.find("result").unwrap());
                }
            } else if valid {
                assert!(text.contains("passed"));
            } else {
                assert!(text.len() < 1300);
                assert!(text.contains(&format!(":1:{}", source.find("result").unwrap() + 1)));
                assert!(
                    text.find("counterexample: {\"x\":255}").unwrap()
                        < text.find("1 | ...").unwrap()
                );
            }
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn cli_is_fail_closed_and_emits_machine_readable_results() {
    let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .args(["check", "examples/broken.proof", "--json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["schema_version"], 1);
    assert_eq!(report["diagnostics"][0]["counterexample"]["x"], 255);
    let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .args(["check", "examples/counter.proof", "--typo"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
}
