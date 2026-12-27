use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::Command};

const SOURCE: &str = "fn flag(x: bool) -> bool requires x; ensures result; { x }";
const BASELINE: &str = r#"{"schema_version":1,"semantics":"proof-pure-unsigned-v2","functions":{"flag":{"parameters":[["x","bool"]],"returns":"bool","requires":["x"],"ensures":["result"]}}}"#;

fn inputs() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("flag.gilt"), SOURCE).unwrap();
    fs::write(dir.path().join("review.json"), BASELINE).unwrap();
    dir
}

fn run(dir: &Path, mode: &str, file: &str, success: bool) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir)
        .env("GILT_Z3", dir.join("absent"))
        .args([
            "obligation",
            "flag.gilt",
            "--function",
            "flag",
            "--baseline",
            "review.json",
            mode,
            file,
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.success(), success, "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn exports_the_reviewed_boolean_queries_without_a_solver() {
    let dir = inputs();
    let dir = dir.path();
    let report = run(dir, "--out", "bundle.json", true);
    let bytes = fs::read(dir.join("bundle.json")).unwrap();
    let bundle: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        report["bundle_sha256"],
        format!("{:x}", Sha256::digest(bytes))
    );
    assert_eq!(bundle["schema_version"], 1);
    assert_eq!(bundle["function"], "flag");
    assert_eq!(bundle["proof_mode"], "inline");
    assert_eq!(bundle["semantics"], "proof-pure-unsigned-v2");
    assert_eq!(
        bundle["source_sha256"],
        format!("{:x}", Sha256::digest(SOURCE))
    );
    assert_eq!(
        bundle["baseline_sha256"],
        format!("{:x}", Sha256::digest(BASELINE))
    );
    assert_eq!(bundle["producer_sha256"].as_str().unwrap().len(), 64);
    let prefix = "; proof-pure-unsigned-v2: flag
(set-logic ALL)
(set-option :timeout 5000)
(declare-const p0 Bool)
(define-fun v0 () Bool p0)
(define-fun v1 () Bool true)
(define-fun v2 () Bool (and true (=> true v1)))
(define-fun v3 () Bool (and true v0))
(assert true)
";
    assert_eq!(
        bundle["admission"],
        format!("{prefix}(assert (and v2 v3))\n(check-sat)\n")
    );
    assert_eq!(
        bundle["violation"],
        format!(
            "{prefix}(define-fun v4 () Bool p0)
(define-fun v5 () Bool true)
(define-fun v6 () Bool v4)
(define-fun v7 () Bool true)
(define-fun v8 () Bool (and true (=> true v7)))
(define-fun v9 () Bool (and true v6))
(assert (or (not v2) (and v3 (not (and v5 v8 v9)))))
(check-sat)
"
        )
    );
}

#[test]
fn matching_rejects_another_valid_export_and_a_negated_goal() {
    let dir = inputs();
    let dir = dir.path();
    run(dir, "--out", "original", true);
    let report = run(dir, "--check", "original", true);
    assert_eq!(report["status"], "matched");
    assert_eq!(report["proof"], "not_run");
    assert_eq!(report["certificate_replay"], "not_run");

    fs::write(dir.join("flag.gilt"), SOURCE.replace("{ x }", "{ true }")).unwrap();
    run(dir, "--out", "other", true);
    run(dir, "--check", "other", true);
    fs::write(dir.join("flag.gilt"), SOURCE).unwrap();
    let rejected = run(dir, "--check", "other", false);
    assert!(
        rejected["error"]
            .as_str()
            .unwrap()
            .contains("source_sha256")
    );

    let mut bundle: Value =
        serde_json::from_slice(&fs::read(dir.join("original")).unwrap()).unwrap();
    let violation = bundle["violation"].as_str().unwrap();
    let goal = "(or (not v2) (and v3 (not (and v5 v8 v9))))";
    assert!(violation.contains(goal));
    bundle["violation"] = violation.replace(goal, &format!("(not {goal})")).into();
    fs::write(dir.join("negated"), bundle.to_string()).unwrap();
    let rejected = run(dir, "--check", "negated", false);
    assert!(rejected["error"].as_str().unwrap().contains("violation"));
    assert_eq!(
        fs::read_to_string(dir.join("review.json")).unwrap(),
        BASELINE
    );
}

#[test]
fn every_field_is_required_and_bound_to_the_current_inputs() {
    let dir = inputs();
    let dir = dir.path();
    run(dir, "--out", "original", true);
    let bytes = fs::read(dir.join("original")).unwrap();
    let original: Value = serde_json::from_slice(&bytes).unwrap();
    for (field, value) in [
        ("schema_version", Value::from(2)),
        ("fragment", "integer".into()),
        ("semantics", "other".into()),
        ("producer_sha256", "0".repeat(64).into()),
        ("proof_mode", "modular".into()),
        ("function", "other".into()),
        (
            "baseline_sha256",
            format!("{:x}", Sha256::digest(format!("{BASELINE}\n"))).into(),
        ),
        ("admission", "(assert true)\n(check-sat)\n".into()),
        ("certificate", "unchecked".into()),
    ] {
        let mut altered = original.clone();
        altered[field] = value;
        fs::write(dir.join("altered"), altered.to_string()).unwrap();
        let report = run(dir, "--check", "altered", false);
        assert_eq!(report["status"], "failed");
        assert!(
            report["error"].as_str().unwrap().contains(field),
            "{report}"
        );
    }
    let text = original.to_string();
    let mut invalid_mode = original;
    invalid_mode["proof_mode"] = serde_json::json!({"inline": null});
    for invalid in [
        invalid_mode.to_string(),
        text.replace('{', r#"{"function":"flag","#),
        text[..text.len() - 1].into(),
    ] {
        fs::write(dir.join("invalid"), invalid).unwrap();
        run(dir, "--check", "invalid", false);
    }
    run(dir, "--out", "original", false);
    assert_eq!(fs::read(dir.join("original")).unwrap(), bytes);
    fs::write(
        dir.join("flag.gilt"),
        SOURCE.replace("requires x", "requires true"),
    )
    .unwrap();
    let report = run(dir, "--check", "original", false);
    assert!(
        report["error"]
            .as_str()
            .unwrap()
            .contains("contract-changed")
    );
}

#[test]
fn rejects_integer_subexpressions_even_with_a_boolean_signature() {
    let dir = inputs();
    let dir = dir.path();
    fs::write(dir.join("flag.gilt"), SOURCE.replace("{ x }", "{ 1 == 1 }")).unwrap();
    let report = run(dir, "--out", "bundle", false);
    assert!(
        report["error"].as_str().unwrap().contains("unsupported"),
        "{report}"
    );
    assert!(!dir.join("bundle").exists());
}
