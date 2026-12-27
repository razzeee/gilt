use serde_json::{Value, json};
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
fn replays_a_boolean_refutation_without_z3() {
    let dir = inputs();
    let dir = dir.path();
    let generated = run(dir, "--generate", "proof", true);
    assert_eq!(generated["status"], "generated");
    assert_eq!(generated["certificate_replay"], "not_run");
    assert_eq!(generated["checker"], "boolean-split-v1");
    assert_eq!(generated["limits"]["parameters"], 12);
    let bytes = fs::read(dir.join("proof")).unwrap();
    let proof: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(proof["witness"], serde_json::json!([true]));
    assert_eq!(proof["steps"], serde_json::json!(["0", "1", ""]));
    let checked = run(dir, "--replay", "proof", true);
    assert_eq!(checked["status"], "replayed");
    assert_eq!(checked["certificate_replay"], "passed");
    assert_eq!(checked["proof"], "not_run");
    assert_eq!(
        checked["certificate_sha256"],
        format!("{:x}", Sha256::digest(bytes))
    );
    run(dir, "--check", "proof", false);
    run(dir, "--out", "bundle", true);
    run(dir, "--replay", "bundle", false);
}

#[test]
fn replay_rejects_bad_inferences_and_checks_the_witness_separately() {
    let dir = inputs();
    let dir = dir.path();
    run(dir, "--generate", "valid", true);
    let bytes = fs::read(dir.join("valid")).unwrap();
    let original: Value = serde_json::from_slice(&bytes).unwrap();
    for (field, replacement, reason) in [
        ("steps", json!([]), "final contradiction"),
        ("steps", json!(["0", "1"]), "final contradiction"),
        ("steps", json!(["1", ""]), "split premises"),
        ("steps", json!(["1", "1", ""]), "split premises"),
        ("steps", json!(["0", "0", "1", ""]), "unused"),
        ("steps", json!(["?", "1", ""]), "assignment"),
        ("witness", json!([false]), "admission witness"),
        ("witness", json!([]), "admission witness"),
        ("format", json!("unknown"), "format"),
    ] {
        let mut bad = original.clone();
        bad[field] = replacement;
        fs::write(dir.join("bad"), bad.to_string()).unwrap();
        let rejected = run(dir, "--replay", "bad", false);
        assert_eq!(rejected["certificate_replay"], "failed");
        assert!(
            rejected["error"].as_str().unwrap().contains(reason),
            "{rejected}"
        );
    }
    fs::write(dir.join("bad"), &bytes[..bytes.len() - 1]).unwrap();
    run(dir, "--replay", "bad", false);
    let array = json!([
        original["format"],
        original["obligation"],
        original["witness"],
        original["steps"]
    ]);
    fs::write(dir.join("bad"), array.to_string()).unwrap();
    run(dir, "--replay", "bad", false);
}

#[test]
fn a_complete_tree_cannot_prove_a_false_goal() {
    let dir = inputs();
    let dir = dir.path();
    run(dir, "--generate", "valid", true);
    let mut proof: Value = serde_json::from_slice(&fs::read(dir.join("valid")).unwrap()).unwrap();
    let goal = "(or (not v2) (and v3 (not (and v5 v8 v9))))";
    let negated = format!("(not {goal})");
    for (before, after) in [
        ("(assert true)", "(assert false)"),
        (goal, negated.as_str()),
    ] {
        let mut bad = proof.clone();
        let query = proof["obligation"]["violation"].as_str().unwrap();
        assert!(query.contains(before));
        bad["obligation"]["violation"] = query.replace(before, after).into();
        fs::write(dir.join("bad"), bad.to_string()).unwrap();
        let error = run(dir, "--replay", "bad", false);
        assert!(error["error"].as_str().unwrap().contains("violation"));
    }
    fs::write(dir.join("flag.gilt"), SOURCE.replace("{ x }", "{ true }")).unwrap();
    run(dir, "--generate", "other", true);
    run(dir, "--replay", "other", true);
    fs::write(dir.join("flag.gilt"), SOURCE).unwrap();
    let rejected = run(dir, "--replay", "other", false);
    assert!(
        rejected["error"]
            .as_str()
            .unwrap()
            .contains("source_sha256")
    );

    fs::write(dir.join("flag.gilt"), SOURCE.replace("{ x }", "{ false }")).unwrap();
    run(dir, "--out", "faulty", true);
    proof["obligation"] = serde_json::from_slice(&fs::read(dir.join("faulty")).unwrap()).unwrap();
    fs::write(dir.join("forged"), proof.to_string()).unwrap();
    let rejected = run(dir, "--replay", "forged", false);
    assert!(
        rejected["error"]
            .as_str()
            .unwrap()
            .contains("does not refute"),
        "{rejected}"
    );
    let failed = run(dir, "--generate", "new", false);
    assert_eq!(failed["counterexample"], json!({"x": true}));
    assert_eq!(failed["diagnostic"]["code"], "postcondition");
    assert!(!dir.join("new").exists());
}

#[test]
fn zero_parameters_still_require_a_refutation() {
    let dir = inputs();
    let dir = dir.path();
    fs::write(
        dir.join("flag.gilt"),
        "fn flag() -> bool ensures result; { true }",
    )
    .unwrap();
    fs::write(
        dir.join("review.json"),
        BASELINE
            .replace(r#"[["x","bool"]]"#, "[]")
            .replace(r#"["x"]"#, "[]"),
    )
    .unwrap();
    run(dir, "--generate", "valid", true);
    run(dir, "--replay", "valid", true);
    let proof: Value = serde_json::from_slice(&fs::read(dir.join("valid")).unwrap()).unwrap();
    assert_eq!(proof["steps"], json!([""]));
    assert_eq!(proof["witness"], json!([]));
}

#[test]
fn resource_limits_stop_generation_and_replay() {
    let dir = inputs();
    let dir = dir.path();
    fs::File::create(dir.join("large"))
        .unwrap()
        .set_len(4_194_305)
        .unwrap();
    let rejected = run(dir, "--replay", "large", false);
    assert!(rejected["error"].as_str().unwrap().contains("byte limit"));
    let params = (0..13)
        .map(|i| format!("p{i}: bool"))
        .collect::<Vec<_>>()
        .join(", ");
    let reviewed = (0..13)
        .map(|i| json!([format!("p{i}"), "bool"]))
        .collect::<Vec<_>>();
    let mut baseline: Value = serde_json::from_str(BASELINE).unwrap();
    baseline["functions"]["flag"]["parameters"] = json!(reviewed);
    baseline["functions"]["flag"]["requires"] = json!([]);
    fs::write(dir.join("review.json"), baseline.to_string()).unwrap();
    fs::write(
        dir.join("flag.gilt"),
        format!("fn flag({params}) -> bool ensures result; {{ true }}"),
    )
    .unwrap();
    let rejected = run(dir, "--generate", "new", false);
    assert!(
        rejected["error"].as_str().unwrap().contains("work limit"),
        "{rejected}"
    );
    assert!(!dir.join("new").exists());
}

#[test]
fn nested_splits_cover_conditionals_and_boolean_operators() {
    let dir = inputs();
    let dir = dir.path();
    fs::write(dir.join("flag.gilt"), "fn flag(x: bool, y: bool) -> bool ensures result == (x != y); { if x { !y } else { y && (x || true) } }").unwrap();
    fs::write(
        dir.join("review.json"),
        BASELINE
            .replace(r#"[["x","bool"]]"#, r#"[["x","bool"],["y","bool"]]"#)
            .replace(r#"["x"]"#, "[]")
            .replace("result", "(result == (x != y))"),
    )
    .unwrap();
    run(dir, "--generate", "valid", true);
    let mut proof: Value = serde_json::from_slice(&fs::read(dir.join("valid")).unwrap()).unwrap();
    assert_eq!(
        proof["steps"],
        json!(["00", "01", "0", "10", "11", "1", ""])
    );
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
            "--replay",
            "valid",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).contains("certificate replayed"));
    proof["steps"].as_array_mut().unwrap().remove(2);
    fs::write(dir.join("partial"), proof.to_string()).unwrap();
    let rejected = run(dir, "--replay", "partial", false);
    assert!(
        rejected["error"]
            .as_str()
            .unwrap()
            .contains("split premises")
    );
}

#[test]
fn impossible_preconditions_cannot_earn_a_certificate() {
    let dir = inputs();
    let dir = dir.path();
    run(dir, "--generate", "valid", true);
    let mut proof: Value = serde_json::from_slice(&fs::read(dir.join("valid")).unwrap()).unwrap();
    fs::write(
        dir.join("flag.gilt"),
        SOURCE.replace("requires x", "requires false"),
    )
    .unwrap();
    fs::write(
        dir.join("review.json"),
        BASELINE.replace(r#"["x"]"#, r#"["false"]"#),
    )
    .unwrap();
    let rejected = run(dir, "--generate", "new", false);
    assert!(rejected["error"].as_str().unwrap().contains("no input"));
    assert!(!dir.join("new").exists());
    run(dir, "--out", "bundle", true);
    proof["obligation"] = serde_json::from_slice(&fs::read(dir.join("bundle")).unwrap()).unwrap();
    fs::write(dir.join("forged"), proof.to_string()).unwrap();
    let rejected = run(dir, "--replay", "forged", false);
    assert!(
        rejected["error"]
            .as_str()
            .unwrap()
            .contains("admission witness")
    );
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
