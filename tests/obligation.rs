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
fn obligation_errors_identify_the_expression_in_both_formats() {
    let temp = inputs();
    let dir = temp.path();
    for expr in ["missing", ")", "false"] {
        let source = SOURCE.replace("{ x }", &format!("{{ {expr} }}"));
        fs::write(dir.join("flag.gilt"), &source).unwrap();
        let report = run(dir, "--generate", "proof", false);
        let diagnostic = &report["diagnostic"];
        let at = if expr == "false" {
            source.find("result")
        } else {
            source.rfind(expr)
        }
        .unwrap();
        assert_eq!(diagnostic["start"], at, "{report}");
        let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args([
                "obligation",
                "flag.gilt",
                "--function",
                "flag",
                "--baseline",
                "review.json",
                "--generate",
                "proof",
            ])
            .output()
            .unwrap();
        let text = String::from_utf8(output.stderr).unwrap();
        assert!(
            text.contains(&format!("bytes {at}..{}", diagnostic["end"])),
            "{text}"
        );
        assert!(text.contains(if expr == "false" { "result" } else { expr }));
    }
}

#[test]
#[ignore = "requires Z3 and GCC"]
fn build_requires_fresh_boolean_replay() {
    let temp = inputs();
    let dir = temp.path();
    fs::write(
        dir.join("flag.gilt"),
        "fn flag(x: bool) -> bool ensures result; { true }",
    )
    .unwrap();
    fs::write(dir.join("review.json"), BASELINE.replace(r#"["x"]"#, "[]")).unwrap();
    let generated = run(dir, "--generate", "proof", true);
    let cache = tempfile::tempdir().unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(cache.path(), fs::Permissions::from_mode(0o700)).unwrap();
    }
    let build = |out: &str| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_gilt"));
        cmd.current_dir(dir)
            .env("GILT_PROOF_CACHE", cache.path())
            .args([
                "build",
                "flag.gilt",
                "--baseline",
                "review.json",
                "--target",
                "native",
                "--target",
                "web",
                "--target",
                "wasm",
                "--out",
                out,
                "--require-replay",
                "proof",
            ]);
        cmd
    };
    let output = build("app").output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["source_proof"]["status"], "passed");
    assert_eq!(report["certificate_replay"], "passed");
    assert_eq!(
        report["replay"]["certificate_sha256"],
        generated["certificate_sha256"]
    );
    assert_eq!(report["replay"]["checker"], "boolean-split-v1");
    for component in [
        "inline SMT translation",
        "source admission interpreter",
        "Boolean split checker",
    ] {
        assert!(
            report["replay"]["trust"]
                .as_array()
                .unwrap()
                .contains(&json!(component))
        );
        assert!(String::from_utf8_lossy(&output.stderr).contains(component));
    }
    assert_eq!(report["artifacts"].as_array().unwrap().len(), 3);
    for artifact in report["artifacts"].as_array().unwrap() {
        assert_eq!(artifact["certificate_replay"], "passed");
        let bytes = fs::read(dir.join("app").join(artifact["path"].as_str().unwrap())).unwrap();
        assert_eq!(artifact["sha256"], format!("{:x}", Sha256::digest(bytes)));
        assert_eq!(artifact["execution"], "not-run");
        assert_eq!(artifact["translation_validation"], "not-run");
    }
    assert!(String::from_utf8_lossy(&output.stderr).contains("certificate replay: passed"));
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(dir.join("app/build.json")).unwrap()).unwrap(),
        report
    );
    let snapshot = || {
        fs::read_dir(dir.join("app"))
            .unwrap()
            .map(|file| {
                let file = file.unwrap();
                (file.file_name(), fs::read(file.path()).unwrap())
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let prior = snapshot();
    let reject = |cmd: &mut Command, reason: &str| {
        let output = cmd.output().unwrap();
        assert!(!output.status.success(), "{output:?}");
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["source_proof"]["status"], "passed");
        #[cfg(any(target_os = "linux", target_vendor = "apple"))]
        assert_eq!(report["source_proof"]["cache_hits"], 2);
        assert_eq!(report["certificate_replay"], "failed");
        assert!(
            report["replay"]["error"].as_str().unwrap().contains(reason),
            "{report}"
        );
        assert!(String::from_utf8_lossy(&output.stderr).contains(reason));
        assert_eq!(snapshot(), prior);
        assert!(!dir.join("new").exists());
    };
    reject(
        build("new").env("GILT_REPLAY_CHECKER", dir.join("absent")),
        "checker",
    );
    reject(build("new").args(["--replay-timeout-ms", "0"]), "timed out");
    #[cfg(target_os = "linux")]
    {
        use rustix::fs::{CWD, Mode, mkfifoat};
        fs::rename(dir.join("proof"), dir.join("valid")).unwrap();
        mkfifoat(CWD, dir.join("proof"), Mode::RUSR | Mode::WUSR).unwrap();
        reject(
            build("new").args(["--replay-timeout-ms", "300"]),
            "timed out",
        );
        fs::rename(dir.join("valid"), dir.join("proof")).unwrap();
    }
    let source = fs::read_to_string(dir.join("flag.gilt")).unwrap();
    fs::write(dir.join("flag.gilt"), format!("{source}\n")).unwrap();
    reject(&mut build("new"), "source_sha256");
    fs::write(dir.join("flag.gilt"), source).unwrap();
    let other = inputs();
    run(other.path(), "--generate", "other.cert", true);
    fs::copy(other.path().join("other.cert"), dir.join("proof")).unwrap();
    reject(&mut build("new"), "baseline_sha256");
    fs::write(dir.join("proof"), b"{").unwrap();
    reject(&mut build("new"), "EOF");
    let fresh = build("new")
        .env_remove("GILT_PROOF_CACHE")
        .output()
        .unwrap();
    assert!(!fresh.status.success());
    let report: Value = serde_json::from_slice(&fresh.stdout).unwrap();
    assert_eq!(report["source_proof"]["cache_hits"], 0);
    assert_eq!(report["certificate_replay"], "failed");
    assert!(report["replay"]["error"].as_str().unwrap().contains("EOF"));
    assert!(!dir.join("new").exists());
    fs::File::create(dir.join("proof"))
        .unwrap()
        .set_len(4194305)
        .unwrap();
    reject(&mut build("new"), "byte limit");
    assert!(!build("app").output().unwrap().status.success());
    assert_eq!(snapshot(), prior);
    for (limit, reason) in [
        ("-1", "--replay-timeout-ms"),
        ("60001", "--replay-timeout-ms"),
        ("oops", "--replay-timeout-ms"),
        ("100", "verification missing"),
    ] {
        let mut cmd = build("new");
        if reason == "verification missing" {
            cmd.env("GILT_Z3", dir.join("absent"));
        }
        let output = cmd.args(["--replay-timeout-ms", limit]).output().unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&output.stderr).contains(reason));
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(report["error"].as_str().unwrap().contains(reason));
        assert_eq!(report["source_proof"]["status"], "not-run");
        for field in ["execution", "translation_validation", "certificate_replay"] {
            assert_eq!(report[field], "not-run");
        }
        assert_eq!(snapshot(), prior);
        assert!(!dir.join("new").exists());
    }
}

#[test]
#[ignore = "requires Z3"]
fn transfer_build_distinguishes_omitted_and_unsupported_replay() {
    let temp = inputs();
    let dir = temp.path();
    run(dir, "--generate", "proof", true);
    let transfer = include_str!("../examples/transfer.proof")
        .split_once("\n\n")
        .unwrap()
        .0;
    fs::write(dir.join("transfer.gilt"), transfer).unwrap();
    let command = |args: &str| {
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args(args.split_whitespace())
            .output()
            .unwrap()
    };
    let mut baseline: Value =
        serde_json::from_str(include_str!("../examples/transfer.contracts.json")).unwrap();
    baseline["functions"]
        .as_object_mut()
        .unwrap()
        .retain(|name, _| name == "can_transfer");
    fs::write(dir.join("transfer.json"), baseline.to_string()).unwrap();
    let build = "build transfer.gilt --baseline transfer.json --target web --out";
    let ordinary = command(&format!("{build} app"));
    assert!(ordinary.status.success(), "{ordinary:?}");
    let report: Value = serde_json::from_slice(&ordinary.stdout).unwrap();
    assert_eq!(report["source_proof"]["status"], "passed");
    assert_eq!(report["certificate_replay"], "not-run");
    assert_eq!(report["artifacts"][0]["certificate_replay"], "not-run");
    let required = command(&format!("{build} release --require-replay proof"));
    assert_eq!(required.status.code(), Some(1), "{required:?}");
    assert!(!dir.join("release").exists());
    let report: Value = serde_json::from_slice(&required.stdout).unwrap();
    assert_eq!(report["source_proof"]["status"], "passed");
    assert_eq!(report["certificate_replay"], "failed");
    assert_eq!(report["replay"]["function"], "can_transfer");
    assert!(
        report["replay"]["error"]
            .as_str()
            .unwrap()
            .contains("unsupported")
    );
}

#[test]
#[ignore = "requires Z3"]
fn required_replay_cannot_replace_other_build_checks() {
    let temp = inputs();
    let dir = temp.path();
    run(dir, "--generate", "proof", true);
    let reject = |extra: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args([
                "build",
                "flag.gilt",
                "--baseline",
                "review.json",
                "--target",
                "web",
                "--out",
                "new",
                "--require-replay",
                "proof",
            ])
            .args(extra)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(!dir.join("new").exists());
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        let human = String::from_utf8_lossy(&output.stderr);
        assert!(human.contains("execution: not-run"), "{human}");
        assert!(human.contains("translation validation:"), "{human}");
        report
    };
    let translation = reject(&["--require-translation-validation"]);
    assert_eq!(translation["certificate_replay"], "passed");
    assert_eq!(translation["artifacts"][0]["certificate_replay"], "passed");
    assert_eq!(
        translation["artifacts"][0]["translation_validation"],
        "unsupported"
    );
    fs::write(dir.join("flag.gilt"), SOURCE.replace("{ x }", "{ false }")).unwrap();
    let faulty = reject(&[]);
    assert_ne!(faulty["source_proof"]["status"], "passed");
    assert_eq!(faulty["certificate_replay"], "not-run");
    fs::write(
        dir.join("flag.gilt"),
        "fn flag(x: u8) -> bool ensures result; { true }",
    )
    .unwrap();
    fs::write(
        dir.join("review.json"),
        BASELINE
            .replace(r#"["x"]"#, "[]")
            .replace(r#"["x","bool"]"#, r#"["x","u8"]"#),
    )
    .unwrap();
    let unsupported = reject(&[]);
    assert_eq!(unsupported["source_proof"]["status"], "passed");
    assert_eq!(unsupported["certificate_replay"], "failed");
    assert!(
        unsupported["replay"]["error"]
            .as_str()
            .unwrap()
            .contains("unsupported")
    );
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
