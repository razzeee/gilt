use gilt::{comments, syntax};
use serde_json::{Value, json};
use std::{fs, process::Command};

const SOURCE: &str = "//! Sequence ordering.\n/// Reports whether the inputs match.\n/// Either input can be zero.\nfn same(x:u64,y:u64)->bool{x==y}\ntest zero {same(0,0)}";

#[test]
fn docs_survive_formatting_and_misplaced_notes_are_rejected() {
    let formatted = syntax::format(SOURCE).unwrap();
    assert_eq!(formatted, syntax::format(&formatted).unwrap());
    assert!(formatted.starts_with("//! Sequence ordering.\n\n/// Reports whether the inputs match.\n/// Either input can be zero.\nfn same"));
    assert!(
        comments::violations(&formatted, None, false)
            .unwrap()
            .is_empty()
    );
    assert_eq!(comments::violations(SOURCE, None, true).unwrap().len(), 3);
    for bad in [
        "/// orphan",
        "/// before test\ntest x {true}",
        "/// detached\n\nfn x()->bool{true}",
        "fn x()->bool{//! hidden\ntrue}",
        "fn x()->bool{true} /// trailing",
        "//// note\nfn x()->bool{true}",
    ] {
        assert_eq!(
            comments::violations(bad, None, false).unwrap().len(),
            1,
            "{bad}"
        );
        assert!(syntax::format(bad).is_err());
    }
    let quoted = r#"program { print("https://example.org"); }"#;
    assert!(comments::violations(quoted, None, true).unwrap().is_empty());
}

#[test]
fn both_policies_distinguish_literals_from_comments_across_dialects() {
    for source in [
        include_str!("../examples/browser-search/offline/views.gilt"),
        "view field = { query: value };",
        "json decode = { title: string(64) };",
        r#"program { print("end\"); }"#,
        r#"fn text() -> string { "λ\"//" }"#,
        r#"record Label { ok: bool } fn text() -> string { "λ\"//" }"#,
        r#"enum Flag { On, Off } fn text() -> string { "λ\"//" }"#,
        r#"test text { "λ\"//" != "" }"#,
        "type State = { active: boolean; };",
        "export function same(x: u64): boolean { return x === 1n; }",
    ] {
        for (all, code) in [
            (true, "comment-forbidden"),
            (false, "implementation-comment"),
        ] {
            assert!(comments::violations(source, None, all).unwrap().is_empty());
            let annotated = format!("// before\n{source}\n// after");
            let issues = comments::violations(&annotated, None, all).unwrap();
            assert_eq!(issues.len(), 2, "{source}");
            for (issue, text) in issues.iter().zip(["// before", "// after"]) {
                assert_eq!(issue.code, code);
                assert_eq!(&annotated[issue.start..issue.end], text);
            }
        }
    }
}

#[test]
fn git_policy_allows_existing_notes_only_once() {
    let tmp = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        assert!(
            Command::new("git")
                .current_dir(tmp.path())
                .args(args)
                .output()
                .unwrap()
                .status
                .success()
        )
    };
    git(&["init", "-q"]);
    let path = tmp.path().join("a file.gilt");
    let original = format!("// existing\n{SOURCE}");
    fs::write(&path, &original).unwrap();
    git(&["add", "."]);
    git(&[
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.org",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-qm",
        "fixture",
    ]);
    let lint = |file: &str, options: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(tmp.path())
            .args(["lint", file, "--deny-implementation-comments"])
            .args(options)
            .output()
            .unwrap()
    };
    let flags = ["--changed-since", "HEAD", "--json"];
    let ok = lint("a file.gilt", &flags);
    assert!(ok.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&ok.stdout).unwrap()["status"],
        "passed"
    );
    assert!(lint("a file.gilt", &flags[..2]).status.success());
    assert_eq!(lint("a file.gilt", &[]).status.code(), Some(1));
    let changed = format!("{original}\n// existing\n");
    fs::write(&path, &changed).unwrap();
    let bad = lint("a file.gilt", &flags);
    assert_eq!(bad.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&bad.stdout).unwrap();
    assert_eq!(report["diagnostics"].as_array().unwrap().len(), 1);
    assert_eq!(report["diagnostics"][0]["start"], original.len() + 1);
    assert!(
        String::from_utf8(lint("a file.gilt", &flags[..2]).stdout)
            .unwrap()
            .contains("error[implementation-comment]")
    );
    assert_eq!(fs::read_to_string(path).unwrap(), changed);
    fs::write(tmp.path().join("new.gilt"), "// new").unwrap();
    assert_eq!(lint("new.gilt", &flags).status.code(), Some(1));
    assert_eq!(
        lint("new.gilt", &["--changed-since", "missing"])
            .status
            .code(),
        Some(2)
    );
}

#[test]
fn hover_shows_only_attached_docs() {
    let mut input = Vec::new();
    for message in [
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":"file:///a.gilt","version":1,"text":SOURCE}}}),
        json!({"method":"textDocument/hover","id":1,"params":{"textDocument":{"uri":"file:///a.gilt"},"position":{"line":4,"character":12}}}),
        json!({"method":"shutdown","id":2}),
        json!({"method":"exit"}),
    ] {
        let body = message.to_string();
        input.extend(format!("Content-Length: {}\r\n\r\n{body}", body.len()).bytes());
    }
    let mut out = Vec::new();
    gilt::lsp::serve(&input[..], &mut out).unwrap();
    assert!(
        String::from_utf8(out)
            .unwrap()
            .contains("Reports whether the inputs match.\\nEither input can be zero.")
    );
}
