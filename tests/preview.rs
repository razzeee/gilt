use gilt::{baseline, syntax};
use serde_json::{Value, json};
use std::{fs, process::Command};

const SOURCE: &str = "fn le(x:u8,y:u8) -> bool ensures result == (x <= y); { false }";

fn preview(source: &str, options: &[&str], stale: bool, missing: bool) -> Value {
    let original = source.replace("x >= y", "x <= y");
    reviewed_preview(&snapshot(&original), source, options, stale, missing)
}

fn snapshot(original: &str) -> String {
    serde_json::to_string(&baseline::snapshot(&syntax::parse(original).unwrap())).unwrap()
}

fn reviewed_preview(
    snapshot: &str,
    source: &str,
    options: &[&str],
    stale: bool,
    missing: bool,
) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("input.gilt");
    let protected = dir.path().join("trusted.json");
    fs::write(&path, source).unwrap();
    fs::write(&protected, snapshot).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_gilt"));
    if missing {
        cmd.env("GILT_Z3", dir.path().join("missing"));
    }
    let out = cmd
        .arg("preview")
        .arg(&path)
        .args(["--function", "le", "--baseline"])
        .arg(&protected)
        .arg("--expect")
        .arg(baseline::hash(if stale { "" } else { source }))
        .args(options)
        .output()
        .unwrap();
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        out.status.success(),
        matches!(report["status"].as_str(), Some("checked" | "verified"))
    );
    assert_eq!(fs::read_to_string(path).unwrap(), source);
    assert_eq!(fs::read_to_string(protected).unwrap(), snapshot);
    report
}

#[test]
fn derived_body_is_not_an_editable_range() {
    let source = SOURCE.trim_end_matches(" { false }");
    let report = preview(source, &["--body", "false", "--json"], false, false);
    assert_eq!(report["diagnostics"][0]["code"], "preview-scope");
}

#[test]
#[ignore = "requires Z3"]
fn integer_preview_replays_the_caller_at_current_candidate_offsets() {
    let original = "fn le()->i16 { 0 } fn caller()->u16 { convert<u16>(le()) }";
    let source = original.replace("i16", "int16").replace("u16", "uint16");
    let protected = snapshot(original);
    let check = |options: &[&str]| reviewed_preview(&protected, &source, options, false, false);
    let report = check(&[
        "--prove",
        "--body",
        "-1",
        "--body",
        "convert<int16>(-1)",
        "--body",
        "0",
    ]);
    assert_eq!(report["source_sha256"], baseline::hash(&source));
    assert_eq!(report["baseline_sha256"], baseline::hash(&protected));
    assert_eq!(report["affected"], json!(["caller", "le"]));
    assert_eq!(report["status"], "verified");
    for (i, body, status) in [
        (0, "-1", "unverified"),
        (1, "convert<int16>(-1)", "rejected-by-replay"),
        (2, "0", "verified"),
    ] {
        let candidate = source.replace("{ 0 }", &format!("{{ {body} }}"));
        let attempt = &report["attempts"][i];
        let clean = check(&["--prove", "--body", body]);
        assert_eq!(attempt["status"], status);
        assert_eq!(attempt["candidate_sha256"], baseline::hash(&candidate));
        assert_eq!(attempt["diagnostics"], clean["attempts"][0]["diagnostics"]);
        if i < 2 {
            let d = &attempt["diagnostics"][0];
            assert_eq!(d["code"], "conversion-range");
            assert_eq!(d["start"], candidate.find("convert<uint16>").unwrap());
            assert!(d["message"].as_str().unwrap().contains("-1"));
        }
    }
}

#[test]
fn record_body_preview_reports_affected_callers() {
    let source = "record Item { n: u8 } fn le(x: Item) -> bool { false }
        fn caller(i: Item) -> bool { le(i) }";
    let report = preview(source, &["--body", "x.n <= 7"], false, true);
    assert_eq!(report["attempts"][0]["status"], "proof-pending", "{report}");
    assert_eq!(report["affected"], json!(["caller", "le"]));
}

#[test]
fn static_preview_guards_scope_and_reports_candidate_offsets() {
    let source = format!(
        "{SOURCE} fn caller() -> bool ensures le(0,0); {{ true }} test example {{ caller() }}"
    );
    let args = ["--body", "x < y"];
    let report = preview(&source, &args, false, true);
    assert_eq!(report["attempts"][0]["status"], "proof-pending");
    assert_eq!(report["affected"], json!(["caller", "le"]));
    assert_eq!(report["proof_attempts"], 0);
    assert_eq!(
        preview(&source, &args, true, true)["diagnostics"][0]["code"],
        "stale-source"
    );
    assert_eq!(
        preview(&source.replace("x <= y", "x >= y"), &args, false, true)["diagnostics"][0]["code"],
        "contract-changed"
    );
    let invalid = preview(
        &source,
        &[
            "--body",
            "x == missing",
            "--body",
            "true } test extra { true",
            "--body",
            "x +",
        ],
        false,
        true,
    );
    let a = &invalid["attempts"];
    assert_eq!(
        a[0]["diagnostics"][0]["start"],
        source.find("false").unwrap() + 5
    );
    assert_eq!(a[1]["diagnostics"][0]["code"], "preview-scope");
    assert_eq!(a[2]["diagnostics"][0]["code"], "syntax");
    assert_eq!(
        preview(SOURCE, &["--body", "x <= y", "--prove"], false, true)["status"],
        "unverified"
    );
}

#[test]
#[ignore = "requires Z3"]
fn replay_can_only_reject() {
    let mut args = vec![
        "--prove", "--body", "x < y", "--body", "x > y", "--body", "x <= y",
    ];
    let fast = preview(SOURCE, &args, false, false);
    args.push("--no-replay");
    let slow = preview(SOURCE, &args, false, false);
    assert_eq!(fast["proof_attempts"], 2);
    assert_eq!(slow["proof_attempts"], 3);
    assert_eq!(fast["attempts"][1]["status"], "rejected-by-replay");
    for r in [fast, slow] {
        assert_eq!(r["status"], "verified");
        assert_eq!(
            r["attempts"][2]["candidate_sha256"],
            baseline::hash(SOURCE.replace("false", "x <= y"))
        );
    }
    assert_eq!(
        preview(SOURCE, &args[..5], false, false)["status"],
        "unverified"
    );
    assert_eq!(
        preview(
            SOURCE,
            &["--prove", "--body", "x <= y", "--body", "false"],
            false,
            false
        )["proof_attempts"],
        1
    );
    let tests = format!("{SOURCE} test bad {{ !le(0,0) }}");
    assert_eq!(
        preview(&tests, &["--prove", "--body", "x <= y"], false, false)["status"],
        "unverified"
    );
}

#[test]
#[ignore = "requires Z3"]
fn replay_uses_the_callers_inputs_and_rechecks_admission() {
    let source = "fn le(x:u8,y:u8) -> bool ensures true; { false }
        fn caller(a:u8) -> bool requires le(a,a); ensures result; { a != 0 }";
    let r = preview(
        source,
        &[
            "--prove", "--body", "true", "--body", "x == y", "--body", "x != 0",
        ],
        false,
        false,
    );
    assert_eq!(r["attempts"][1]["status"], "rejected-by-replay");
    assert_eq!(
        r["attempts"][1]["diagnostics"][0]["counterexample"],
        json!({"a":0})
    );
    assert_eq!(r["attempts"][2]["status"], "verified");
}

#[test]
fn repeated_calls_share_a_budget_and_short_circuit() {
    let mut s = "fn f0() -> bool { true }".to_owned();
    for i in 1..=18 {
        s.push_str(&format!(
            "fn f{i}() -> bool {{ f{}() && f{}() }}",
            i - 1,
            i - 1
        ));
    }
    s.push_str("test cheap { true || f18() } test expensive { f18() }");
    let report = gilt::examples(&s);
    assert_eq!(report.tests_passed, 1);
    assert_eq!(report.diagnostics[0].code, "execution-limit");
    assert!(report.diagnostics[0].counterexample.is_none());
}
