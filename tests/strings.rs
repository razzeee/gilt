use gilt::{
    engine::{self, Env, Value},
    syntax,
};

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
}
