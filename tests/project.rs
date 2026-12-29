use serde_json::Value;
use std::{fs, path::Path, process::Command};

mod review;

#[path = "project/prove.rs"]
mod prove;
#[path = "project/versioned_examples.rs"]
mod versioned_examples;
#[path = "project/versioned_verify.rs"]
mod versioned_verify;

fn run(dir: &Path, args: &str, code: i32) -> String {
    let result = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir)
        .args(args.split_whitespace())
        .output()
        .unwrap();
    let text = String::from_utf8(result.stdout).unwrap();
    assert_eq!(
        result.status.code(),
        Some(code),
        "{args}: {text} {}",
        String::from_utf8_lossy(&result.stderr)
    );
    text
}

fn json(dir: &Path, args: &str, code: i32) -> Value {
    let v: Value = serde_json::from_str(&run(dir, &format!("{args} --json"), code)).unwrap();
    assert_eq!(v["exit"], code);
    assert_eq!(v["schema_version"], 2);
    v
}

fn assert_stream(dir: &Path, args: &str, exit: i32, report: &Value) {
    let stream = run(dir, &format!("{args} --jsonl"), exit);
    let mut events: Vec<Value> = stream
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let summary = events.pop().unwrap();
    assert_eq!(summary["event"], "summary");
    assert_eq!(summary["exit"], exit);
    assert_eq!(summary["status"], report["status"]);
    assert_eq!(
        events.iter().map(|e| &e["result"]).collect::<Vec<_>>(),
        report["results"]
            .as_array()
            .unwrap()
            .iter()
            .collect::<Vec<_>>()
    );
}

fn project() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    json(d.path(), "init", 0);
    d
}

fn assert_rename(text: &str) {
    for expected in ["bad.proof", "rename", "bad.gilt"] {
        assert!(text.contains(expected), "{text}");
    }
}

fn assert_source_path(diagnostic: &Value) {
    assert_eq!(diagnostic["code"], "source-path", "{diagnostic}");
    assert_rename(diagnostic["message"].as_str().unwrap());
}

#[test]
fn legacy_build_inputs_fail_source_proof_before_replay_or_publication() {
    let d = tempfile::tempdir().unwrap();
    for input in ["bad.proof", "missing.gilt --view bad.proof"] {
        let cmd = format!("build {input} --target web --baseline missing.json --out result");
        let proof: Value = serde_json::from_str(&run(d.path(), &cmd, 1)).unwrap();
        assert_eq!(proof["status"], "failed");
        assert_source_path(&proof["diagnostics"][0]);
        let replay = format!("{cmd} --require-replay proof");
        let report: Value = serde_json::from_str(&run(d.path(), &replay, 1)).unwrap();
        assert_eq!(report["source_proof"], proof);
        for field in ["certificate_replay", "execution", "translation_validation"] {
            assert_eq!(report[field], "not-run");
        }
        assert!(!d.path().join("result").exists());
    }
}

#[test]
fn legacy_sources_are_rejected_before_reading_or_formatting() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    let path = dir.join("bad.proof");
    for contents in [None, Some("fn bad()->bool ensures result; {false}")] {
        if let Some(text) = contents {
            fs::write(&path, text).unwrap();
        }
        for cmd in ["check", "test", "lint", "prove", "fmt"] {
            assert_rename(&run(dir, &format!("{cmd} bad.proof"), 1));
            if cmd != "fmt" {
                let report: Value =
                    serde_json::from_str(&run(dir, &format!("{cmd} bad.proof --json"), 1)).unwrap();
                assert_eq!(report["status"], "failed");
                assert_source_path(&report["diagnostics"][0]);
            }
        }
        assert_eq!(fs::read_to_string(&path).ok().as_deref(), contents);
    }
}

#[test]
fn legacy_source_stops_discovery_before_any_file_is_processed() {
    let d = project();
    let dir = d.path();
    let good = dir.join("src/main.gilt");
    let unformatted = "fn good()->bool{true}";
    fs::write(&good, unformatted).unwrap();
    fs::write(
        dir.join("src/bad.proof"),
        "fn bad()->bool ensures result; {false}",
    )
    .unwrap();
    for mixed in [true, false] {
        if !mixed {
            fs::remove_file(&good).unwrap();
        }
        for cmd in [
            "check",
            "fmt",
            "verify",
            "--cli-version 2 test",
            "check missing/bad.proof --edition 1",
            "induction bad.proof",
            "--cli-version 2 verify bad.proof --trusted-ref HEAD",
            "prove bad.proof --cli-version 2",
        ] {
            assert_rename(&run(dir, cmd, 2));
            let report = json(dir, cmd, 2);
            assert_stream(dir, cmd, 2, &report);
            let rows = report["results"].as_array().unwrap();
            assert_eq!(rows.len(), 1, "{report}");
            assert_rename(rows[0]["detail"].as_str().unwrap());
        }
        if mixed {
            assert_eq!(fs::read_to_string(&good).unwrap(), unformatted);
        }
    }
}

#[test]
fn manifest_rejects_legacy_paths_before_resolving_files() {
    let d = project();
    let dir = d.path();
    let path = dir.join("gilt.json");
    let original: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for key in ["sources", "benchmarks", "key", "value"] {
        let mut m = original.clone();
        match key {
            "key" => m["verify"]["examples"] = serde_json::json!({"bad.proof":"expected.gilt"}),
            "value" => m["verify"]["examples"]["src/main.gilt"] = "bad.proof".into(),
            _ => m[key] = serde_json::json!(["bad.proof"]),
        }
        fs::write(&path, m.to_string()).unwrap();
        assert_rename(&run(dir, "check", 2));
    }
    fs::write(path, original.to_string()).unwrap();
    json(dir, "check", 0);
    let cmd = "--cli-version 2 test src/main.gilt --examples bad.proof";
    let report = json(dir, cmd, 2);
    assert_rename(report["results"][0]["detail"].as_str().unwrap());
    assert_stream(dir, cmd, 2, &report);
}

#[test]
fn legacy_suffix_is_allowed_for_contract_json_and_test_names() {
    let d = project();
    let dir = d.path();
    let path = dir.join("gilt.json");
    let mut m: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    m["verify"]["contracts"] = "src/review.proof".into();
    fs::rename(dir.join("contracts.json"), dir.join("src/review.proof")).unwrap();
    fs::write(&path, m.to_string()).unwrap();
    json(dir, "check", 0);
    let report = json(dir, "verify", 0);
    assert_eq!(report["status"], "passed");
    let text = run(dir, "test --filter bad.proof --json", 1);
    assert!(!text.contains("rename"), "{text}");
    fs::copy(dir.join("src/main.gilt"), dir.join("src/bad.proof")).unwrap();
    assert_rename(&run(dir, "check", 2));
    m["verify"]["contracts"] = "src/bad.proof".into();
    fs::remove_file(dir.join("src/review.proof")).unwrap();
    fs::write(&path, m.to_string()).unwrap();
    assert_rename(&run(dir, "check", 2));
}

#[test]
fn contract_json_cannot_also_be_an_explicit_legacy_source() {
    let d = project();
    let dir = d.path();
    let path = dir.join("gilt.json");
    let mut m: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    fs::rename(dir.join("contracts.json"), dir.join("src/bad.proof")).unwrap();
    m["verify"]["contracts"] = "src/bad.proof".into();
    m["sources"] = serde_json::json!(["src", "src/bad.proof"]);
    fs::write(path, m.to_string()).unwrap();
    assert_rename(&run(dir, "check", 2));
}

#[test]
fn history_and_runtime_report_legacy_source_diagnostics() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    for cmd in [
        "history bad.proof",
        "runtime missing.gilt --verify --baseline bad.proof",
        "runtime bad.proof --out result",
    ] {
        let text = run(dir, cmd, 1);
        assert!(text.contains("error[source-path]"), "{text}");
        assert_rename(&text);
        assert!(!dir.join("result").exists());
    }
    let summary: Value = serde_json::from_str(&run(dir, "history bad.proof --json", 1)).unwrap();
    let stream = run(dir, "history bad.proof --jsonl", 1);
    assert_eq!(stream.lines().count(), 1);
    assert_eq!(serde_json::from_str::<Value>(&stream).unwrap(), summary);
    assert_eq!(summary["event"], "summary");
    assert_eq!(summary["exit"], 1);
    assert_source_path(&summary["diagnostic"]);
}

#[test]
fn bench_workflow_json_keeps_manifest_and_round_errors_on_stderr() {
    let d = tempfile::tempdir().unwrap();
    for rounds in ["1", "0", "31"] {
        let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(d.path())
            .args([
                "bench-workflow",
                "missing.json",
                "--out",
                "result",
                "--json",
            ])
            .args(["--rounds", rounds])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "rounds: {rounds}");
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.starts_with("gilt: "), "{stderr}");
        assert_eq!(stderr.contains("rounds must be in 1..=30"), rounds != "1");
        assert!(!d.path().join("result").exists());
    }
}

#[test]
fn secondary_sources_are_checked_before_other_inputs_and_outputs() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    fs::write(
        dir.join("work.json"),
        r#"{"schema_version":1,"base":"bad.proof","baseline":"missing.json","cases":[]}"#,
    )
    .unwrap();
    for cmd in [
        "baseline missing.gilt --view bad.proof --out result",
        "contract-compare missing.gilt bad.proof --function f",
        "contract-alternatives missing.gilt --examples bad.proof",
        "chunk missing.gilt bad.proof --baseline missing.json --out result",
        "merge missing.gilt artifact.json --baseline missing.json --out bad.proof",
        "lint --deny-comments missing.gilt bad.proof",
    ] {
        assert_rename(&run(dir, cmd, 1));
        let report: Value = serde_json::from_str(&run(dir, &format!("{cmd} --json"), 1)).unwrap();
        if cmd.starts_with("contract-compare ") {
            assert_source_path(&report["diagnostic"]);
        } else {
            assert_source_path(&report["diagnostics"][0]);
        }
        assert!(!dir.join("result").exists());
        assert!(!dir.join("bad.proof").exists());
    }
    let report: Value =
        serde_json::from_str(&run(dir, "bench-workflow work.json --out result --json", 1)).unwrap();
    assert_eq!(report["status"], "failed");
    assert_rename(report["error"].as_str().unwrap());
    let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir)
        .args(["bench-workflow", "work.json", "--out", "result"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert_rename(&String::from_utf8_lossy(&output.stderr));
    assert!(!dir.join("result").exists());
}

#[test]
fn workspace_and_web_reject_legacy_modules() {
    let err = gilt::workspace_manifest::parse(br#"[{"file":"missing.gilt"},{"file":"bad.proof"}]"#)
        .err()
        .unwrap();
    assert_rename(&err.to_string());
    let output = Command::new(env!("CARGO_BIN_EXE_gilt-web"))
        .args(["baseline", "bad.proof"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert_rename(&String::from_utf8_lossy(&output.stderr));
}

#[test]
fn versioned_build_identifies_the_exact_module_and_skipped_checks() {
    use sha2::{Digest, Sha256};
    let d = project();
    let dir = d.path();
    run(dir, "baseline src/main.gilt --out reviewed.json", 0);
    let args =
        "build src/main.gilt --cli-version 2 --baseline reviewed.json --target web --out app";
    let report = json(dir, args, 0);
    let rows = report["results"].as_array().unwrap();
    let digest = format!(
        "{:x}",
        Sha256::digest(fs::read(dir.join("app/program.mjs")).unwrap())
    );
    let artifact = rows.iter().find(|r| r["phase"] == "artifact").unwrap();
    assert_eq!(artifact["sha256"], digest);
    assert_eq!(artifact["entry_points"][0], "matches_byte");
    assert_eq!(artifact["target"], "web");
    fs::remove_dir_all(dir.join("app")).unwrap();
    let human = run(dir, args, 0);
    for text in [
        "scope  file",
        "source  src/main.gilt",
        "passed  source-proof",
        "skipped  certificate-replay",
        "skipped  executable-validation",
        "app/program.mjs",
        "matches_byte",
        &digest,
    ] {
        assert!(human.contains(text), "{human}");
    }
    fs::remove_dir_all(dir.join("app")).unwrap();
    assert_stream(dir, args, 0, &report);
}

#[test]
fn versioned_build_publishes_all_reviewed_project_sources_together() {
    let d = project();
    let dir = d.path();
    fs::copy(dir.join("src/main.gilt"), dir.join("src/other.gilt")).unwrap();
    let mut trusted: Value =
        serde_json::from_slice(&fs::read(dir.join("contracts.json")).unwrap()).unwrap();
    trusted["src/other.gilt"] = trusted["src/main.gilt"].clone();
    fs::write(dir.join("contracts.json"), trusted.to_string()).unwrap();
    let args = "--cli-version 2 build --target wasm --out app";
    fs::write(
        dir.join("src/other.gilt"),
        "fn matches_byte(x:u8)->bool ensures result == (x == 7); {false}",
    )
    .unwrap();
    let failure = json(dir, args, 1);
    assert!(
        failure["results"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["phase"] == "diagnostic" && r["id"] == "src/other.gilt")
    );
    assert!(!dir.join("app").exists());
    fs::copy(dir.join("src/main.gilt"), dir.join("src/other.gilt")).unwrap();
    let report = json(dir, args, 0);
    let rows = report["results"].as_array().unwrap();
    assert!(
        rows.iter()
            .any(|r| r["phase"] == "scope" && r["id"] == "project")
    );
    for file in ["src/main.gilt", "src/other.gilt"] {
        let path = format!("app/{file}/program.wasm");
        assert!(dir.join(&path).is_file());
        assert!(
            rows.iter()
                .any(|r| r["phase"] == "artifact" && r["id"] == path && r["source"] == file)
        );
    }
}

#[test]
fn versioned_build_rejects_unsupported_validation_before_proving() {
    let d = project();
    let dir = d.path();
    let args = "--cli-version 2 build --target web --require-translation-validation --out app";
    let report = json(dir, args, 2);
    let human = run(dir, args, 2);
    assert!(human.contains("unsupported"), "{human}");
    let rows = report["results"].as_array().unwrap();
    assert!(human.contains(rows.last().unwrap()["detail"].as_str().unwrap()));
    assert!(!rows.iter().any(|r| r["phase"] == "source-proof"));
    json(dir, "--cli-version 2 build src/main.gilt --out app", 2);
    assert!(!dir.join("app").exists());
}

#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn versioned_build_binds_required_validation_to_native_bytes() {
    let d = project();
    let dir = d.path();
    let args = "--cli-version 2 build --backend direct --require-translation-validation --out app";
    let timeout = json(dir, &format!("{args} --translation-timeout-ms 0"), 3);
    assert!(
        timeout["results"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["phase"] == "executable-validation" && r["status"] == "timed-out")
    );
    assert!(!dir.join("app").exists());
    let report = json(dir, args, 0);
    let rows = report["results"].as_array().unwrap();
    let check = rows
        .iter()
        .find(|r| r["phase"] == "executable-validation")
        .unwrap();
    assert_eq!(check["status"], "passed");
    assert_eq!(check["inputs_checked"], 256);
    assert_eq!(check["entry_points"][0], "matches_byte");
    assert_eq!(
        check["sha256"],
        rows.iter().find(|r| r["phase"] == "artifact").unwrap()["sha256"]
    );
}

#[test]
fn malformed_independent_examples_report_their_own_range() {
    let d = project();
    let dir = d.path();
    fs::write(dir.join("expected.gilt"), b"test bad { \"\xf0\x9f").unwrap();
    commit_review(dir);
    for (args, exit) in [
        ("--cli-version 2 test", 1),
        ("verify", 2),
        ("--cli-version 2 verify --trusted-ref HEAD", 2),
        (
            "--cli-version 2 verify --trusted-ref HEAD --out app --require-replay proof",
            2,
        ),
    ] {
        let report = json(dir, args, exit);
        assert_stream(dir, args, exit, &report);
        assert!(
            report["results"].as_array().unwrap().iter().any(|row| {
                row["id"] == "expected.gilt"
                    && row["diagnostic"]["start"] == 12
                    && row["diagnostic"]["end"] == 14
            }),
            "{report}"
        );
        if args.contains("--out") {
            let rows = report["results"].as_array().unwrap();
            for (phase, status) in [
                ("certificate-replay", "blocked"),
                ("executable-validation", "skipped"),
            ] {
                assert!(
                    rows.iter()
                        .any(|r| r["phase"] == phase && r["status"] == status),
                    "{report}"
                );
            }
            assert!(!dir.join("app").exists());
        }
    }
}

#[test]
fn malformed_policies_report_the_same_range_in_each_output_format() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    fs::write(dir.join("policy.gilt"), b"\n\"\xce\xbb\xf0\x9f").unwrap();
    let induction = "induction policy.gilt";
    let report = json(dir, induction, 1);
    assert_stream(dir, induction, 1, &report);
    let history = "history policy.gilt";
    let summary: Value = serde_json::from_str(&run(dir, "history policy.gilt --json", 1)).unwrap();
    let stream: Value = serde_json::from_str(&run(dir, "history policy.gilt --jsonl", 1)).unwrap();
    assert_eq!(summary, stream);
    let row = report["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["phase"] == "diagnostic")
        .unwrap();
    for diagnostic in [&row["diagnostic"], &summary["diagnostic"]] {
        assert_eq!(diagnostic["code"], "syntax");
        assert_eq!(diagnostic["start"], 4);
        assert_eq!(diagnostic["end"], 6);
    }
    fs::write(dir.join("ok.gilt"), "fn f() -> bool { true }").unwrap();
    for args in [
        induction,
        history,
        "runtime policy.gilt --verify",
        "runtime ok.gilt --verify --baseline policy.gilt",
    ] {
        let output = run(dir, args, 1);
        assert!(output.contains("policy.gilt:2:3"), "{output}");
    }
}

#[test]
fn malformed_source_blocks_required_replay_before_publication() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    fs::write(dir.join("bad.gilt"), b"fn \xff").unwrap();
    fs::write(dir.join("review.json"), "{}").unwrap();
    let build =
        "build bad.gilt --baseline review.json --target web --out app --require-replay proof";
    let report: Value = serde_json::from_str(&run(dir, build, 1)).unwrap();
    assert_eq!(report["source_proof"]["status"], "failed");
    assert_eq!(report["source_proof"]["diagnostics"][0]["start"], 3);
    for field in ["certificate_replay", "execution", "translation_validation"] {
        assert_eq!(report[field], "not-run");
    }
    let args = format!("--cli-version 2 {build}");
    let report = json(dir, &args, 1);
    assert_stream(dir, &args, 1, &report);
    let rows = report["results"].as_array().unwrap();
    assert!(
        rows.iter()
            .any(|r| r["phase"] == "certificate-replay" && r["status"] == "blocked")
    );
    assert!(
        rows.iter()
            .any(|r| r["diagnostic"]["start"] == 3 && r["diagnostic"]["end"] == 4)
    );
    assert!(!dir.join("app").exists());
}

#[test]
fn versioned_build_reports_required_certificate_replay() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    fs::write(
        dir.join("flag.gilt"),
        "fn flag(x: bool) -> bool requires x; ensures result; { x }",
    )
    .unwrap();
    run(dir, "baseline flag.gilt --out review.json", 0);
    run(
        dir,
        "obligation flag.gilt --function flag --baseline review.json --generate proof",
        0,
    );
    let args = "--cli-version 2 build flag.gilt --baseline review.json --target web --out app --require-replay proof";
    let report = json(dir, args, 0);
    let check = report["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["phase"] == "certificate-replay")
        .unwrap();
    assert_eq!(check["status"], "passed");
    assert_eq!(check["evidence"]["function"], "flag");
    assert_eq!(check["evidence"]["limits"]["timeout_ms"], 10000);
    let human = run(dir, &args.replace("app", "human"), 0);
    assert!(human.contains("Boolean split checker"));
    let stream = run(
        dir,
        &format!("{} --jsonl", args.replace("app", "stream")),
        0,
    );
    let events: Vec<Value> = stream
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(events.last().unwrap()["exit"], 0);
    assert!(events.iter().any(|event| event["result"] == *check));
    fs::write(dir.join("proof"), "{}").unwrap();
    let rejected = json(dir, &args.replace("app", "rejected"), 1);
    assert!(
        rejected["results"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["phase"] == "certificate-replay" && r["status"] == "failed")
    );
    assert!(!dir.join("rejected").exists());
}

#[test]
fn versioned_check_reports_the_same_type_error_at_both_scopes() {
    let d = project();
    let dir = d.path();
    fs::write(dir.join("src/bad.gilt"), "fn bad()->bool { 7 }").unwrap();
    let mut diagnostics = Vec::new();
    for (args, scope) in [
        ("check src/bad.gilt --cli-version 2", "file"),
        ("--cli-version 2 check", "project"),
    ] {
        let report = json(dir, args, 1);
        let rows = report["results"].as_array().unwrap();
        let human = run(dir, args, 1);
        assert_stream(dir, args, 1, &report);
        for (phase, id) in [
            ("scope", scope),
            ("policy", "types"),
            ("source", "src/bad.gilt"),
        ] {
            assert!(rows.iter().any(|r| r["phase"] == phase && r["id"] == id));
            assert!(human.contains(&format!("{phase}  {id}")));
        }
        assert_eq!(human.contains("src/main.gilt"), scope == "project");
        let error = rows.iter().find(|r| r["phase"] == "diagnostic").unwrap();
        assert!(human.contains(error["diagnostic"]["message"].as_str().unwrap()));
        diagnostics.push(error.clone());
    }
    assert_eq!(diagnostics[0], diagnostics[1]);
}

#[test]
fn exhaustive_preserves_legacy_contract_checks_without_running_examples() {
    let d = project();
    let dir = d.path();
    let path = dir.join("src/id.gilt");
    let baseline = fs::read(dir.join("contracts.json")).unwrap();
    fs::write(
        &path,
        "fn id(x:u8)->u8 ensures result == x; { x } test wrong { id(0)==1 }",
    )
    .unwrap();
    let legacy: Value = serde_json::from_str(&run(dir, "check src/id.gilt --json", 0)).unwrap();
    assert_eq!(legacy["schema_version"], 1);
    assert_eq!(legacy["functions"][0]["total_inputs"], 256);
    let report = json(dir, "exhaustive src/id.gilt --cli-version 2", 0);
    assert!(
        report["results"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["phase"] == "exhaustive"
                && r["id"] == "src/id.gilt::id"
                && r["total_inputs"] == 256
                && r["limit"] == 65536)
    );
    fs::write(&path, "fn id(x:u8)->u8 ensures result == x; { 0 }").unwrap();
    json(dir, "check src/id.gilt --cli-version 2", 0);
    run(dir, "check src/id.gilt", 1);
    assert!(run(dir, "exhaustive", 1).contains("counterexample: {\"x\":1}"));
    fs::write(&path, "fn id(x:u64)->u64 ensures result == x; { x }").unwrap();
    json(dir, "--cli-version 2 check", 0);
    assert!(run(dir, "exhaustive src/id.gilt --jsonl", 3).contains("verification-limit"));
    assert_eq!(fs::read(dir.join("contracts.json")).unwrap(), baseline);
}

#[test]
fn invalid_cli_selections_never_run_a_partial_check() {
    let d = project();
    for args in [
        "--cli-version 3 check",
        "check src/main.gilt --cli-version 1",
        "check --cli-version",
        "check --cli-version 2 --cli-version 2",
        "check --cli-version 2 --baseline contracts.json",
        "--cli-version 2 check --jsonl",
        "exhaustive --cli-version 2 --modular",
        "--cli-version 2 fmt",
    ] {
        let report = json(d.path(), args, 2);
        assert_eq!(report["results"].as_array().unwrap().len(), 1);
        assert_eq!(report["results"][0]["phase"], "command");
    }
}

#[test]
fn versioned_check_explains_what_was_skipped() {
    let d = project();
    let text = run(d.path(), "--cli-version 2 check src", 0);
    assert!(text.contains("scope  selection"));
    for stage in ["examples", "exhaustive", "proof"] {
        assert!(text.contains(&format!("skipped  {stage}")));
    }
}

#[test]
fn legacy_and_project_modes() {
    let d = project();
    let dir = d.path();
    json(dir, "init", 2);
    assert_eq!(run(dir, "help test", 0), run(dir, "test --help", 0));
    assert!(run(dir, "help --json", 0).contains("--exact"));
    json(dir, "explain missing-postcondition", 0);
    json(dir, "explain none", 2);
    assert!(run(dir, "verify", 0).contains("verified"));
    let file = dir.join("src/main.gilt");
    fs::write(
        &file,
        "fn large(x:u64)->bool ensures result == (x == 7); { true } test seven {large(7)}",
    )
    .unwrap();
    json(&dir.join("src"), "check", 0);
    json(dir, "test src/main.gilt --edition 1", 0);
    let old: Value = serde_json::from_str(&run(dir, "test src/main.gilt --json", 1)).unwrap();
    assert_eq!(old["schema_version"], 1);
    let trusted = fs::read(dir.join("contracts.json")).unwrap();
    run(dir, "fmt", 0);
    let report = json(dir, "verify", 1);
    assert!(report.to_string().contains("contract-changed"));
    assert_eq!(fs::read(dir.join("contracts.json")).unwrap(), trusted);
    assert!(run(dir, "verify src/main.gilt", 1).contains("selection"));
    json(dir, "test --exact x --filter y", 2);
    json(dir, "test --made-up", 2);
}

#[test]
fn independent_examples_reject_a_consistent_but_wrong_specification() {
    let d = project();
    let dir = d.path();
    let wrong = r#"{"src/main.gilt":{"schema_version":1,"semantics":"proof-pure-unsigned-v2","functions":{"matches_byte":{"parameters":[["x","u8"]],"returns":"bool","requires":[],"ensures":["(result == (x >= 7))"]}}}}"#;
    fs::write(dir.join("contracts.json"), wrong).unwrap();
    fs::write(dir.join("src/main.gilt"),"fn matches_byte(x:u8)->bool ensures result == (x >= 7); {x >= 7} test own {matches_byte(7)}").unwrap();
    run(dir, "fmt", 0);
    json(dir, "test", 0);
    let result = json(dir, "verify", 1);
    let rows = result["results"].as_array().unwrap();
    assert!(
        rows.iter()
            .any(|r| r["phase"] == "proof" && r["status"] == "passed")
    );
    assert!(rows.iter().any(|r| r["phase"] == "trusted-example"
        && r["id"] == "src/main.gilt::upper_neighbor"
        && r["status"] == "failed"));
    assert_eq!(
        fs::read_to_string(dir.join("contracts.json")).unwrap(),
        wrong
    );
    for bad in [
        "",
        "fn replacement()->bool { true } test fake {replacement()}",
    ] {
        fs::write(dir.join("expected.gilt"), bad).unwrap();
        json(dir, "verify", 2);
    }
}

fn commit_review(dir: &Path) {
    for args in [
        vec!["init", "-q"],
        vec!["add", "."],
        vec![
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.org",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-qm",
            "fixture",
        ],
    ] {
        assert!(
            Command::new("git")
                .args(args)
                .current_dir(dir)
                .status()
                .unwrap()
                .success()
        );
    }
}

#[test]
fn documentation_requires_review_for_its_declaration() {
    let d = project();
    let dir = d.path();
    let file = dir.join("src/main.gilt");
    let original = fs::read_to_string(&file).unwrap();
    let approved = format!("/// Matches the byte seven.\n{original}");
    fs::write(&file, &approved).unwrap();
    commit_review(dir);
    json(dir, "verify --reviewed-comments HEAD", 0);
    json(dir, "verify --trusted-ref HEAD", 0);
    for path in ["expected.gilt", "gilt.json", "contracts.json"] {
        let saved = fs::read_to_string(dir.join(path)).unwrap();
        fs::write(dir.join(path), format!("{saved}\n")).unwrap();
        let report = json(dir, "verify --trusted-ref HEAD", 2);
        assert!(report.to_string().contains("trusted input changed"));
        fs::write(dir.join(path), saved).unwrap();
    }
    for changed in [
        approved.replace("Matches the byte seven.", "Use a temporary here."),
        approved.replace("matches_byte", "renamed"),
    ] {
        fs::write(&file, changed).unwrap();
        let report = json(dir, "lint --reviewed-comments HEAD", 1);
        assert!(report.to_string().contains("unreviewed-documentation"));
    }
}

#[test]
fn proof_and_example_results_are_independent() {
    let d = project();
    let dir = d.path();
    let file = dir.join("src/main.gilt");
    let original = fs::read_to_string(&file).unwrap();
    fs::write(
        &file,
        original.replace("matches_byte(7)", "matches_byte(8)"),
    )
    .unwrap();
    let result = json(dir, "verify", 1);
    let rows = result["results"].as_array().unwrap();
    assert!(
        rows.iter()
            .any(|r| r["phase"] == "proof" && r["status"] == "passed")
    );
    assert!(
        rows.iter()
            .any(|r| r["phase"] == "test" && r["status"] == "failed")
    );
    fs::write(&file, original.replace("{\n    (x == 7)", "{\n    true")).unwrap();
    json(dir, "test", 0);
    let result = json(dir, "verify", 1);
    let counterexample = result["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["diagnostic"]["code"] == "postcondition")
        .unwrap();
    assert!(counterexample["diagnostic"]["counterexample"]["x"].is_string());
}

#[cfg(unix)]
#[test]
fn unknown_solver_answer_cannot_pass() {
    use std::os::unix::fs::PermissionsExt;
    let d = project();
    let solver = d.path().join("solver");
    fs::write(&solver,"#!/bin/sh\nif [ \"$1\" = -version ]; then echo 'Z3 version fixture'; else cat >/dev/null; echo sat; echo unknown; fi\n").unwrap();
    fs::set_permissions(&solver, fs::Permissions::from_mode(0o700)).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(d.path())
        .args(["verify", "--json"])
        .env("GILT_Z3", solver)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(3));
    let report: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert!(report.to_string().contains("proof-inconclusive"));
}

#[test]
fn named_examples_and_stale_failures() {
    let d = project();
    let dir = d.path();
    let file = dir.join("tests/bad.gilt");
    fs::write(&file, "test bad { false }").unwrap();
    assert!(run(dir, "test --list", 0).contains("tests/bad.gilt::bad"));
    json(dir, "test --filter absent", 1);
    let lines = run(dir, "test --jsonl", 1)
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(lines.last().unwrap()["event"], "summary");
    assert_eq!(lines.last().unwrap()["exit"], 1);
    let diag = lines.iter().find(|r| r["event"] == "diagnostic").unwrap();
    assert_eq!(diag["result"]["column"], 12);
    assert!(run(dir, "test --failed", 1).contains("1 filtered out"));
    fs::write(&file, "test bad { true }").unwrap();
    assert!(run(dir, "test --failed --show-output", 0).contains("true"));
    fs::write(&file, "test bad { false }").unwrap();
    json(dir, "test --exact tests/bad.gilt::bad", 1);
    fs::remove_file(file).unwrap();
    assert!(run(dir, "test --failed", 1).contains("removed"));
}

#[test]
fn protocol_field_preserves_the_full_u32_range() {
    let d = project();
    let dir = d.path();
    let file = dir.join("src/main.gilt");
    let source = "fn read(uint32: uint32) -> u32 ensures result == uint32; { uint32 }
        fn field(x: u32) -> uint32
            ensures result == x;
            ensures result + 1 <= 4294967296;
        { if x == 0 { 0 } else { read(x) } }
        test u32 { field(4294967295) == 4294967295 && field(0) == 0 }";
    fs::write(&file, source).unwrap();
    run(dir, "samples src/main.gilt", 0);
    for mode in ["", "--modular"] {
        run(dir, &format!("prove src/main.gilt {mode} --json"), 0);
    }
    let report = json(dir, "exhaustive", 3);
    assert_stream(dir, "exhaustive", 3, &report);
    let total = usize::try_from(4294967296_u64).unwrap_or(usize::MAX);
    assert!(
        report["results"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["phase"] == "exhaustive"
                && r["total_inputs"] == total
                && r["admitted_inputs"] == 0),
        "{report}"
    );
    run(dir, "fmt src/main.gilt", 0);
    run(dir, "fmt src/main.gilt --check", 0);
    let formatted = fs::read_to_string(&file).unwrap();
    assert!(
        formatted.contains("fn read(uint32: u32) -> u32"),
        "{formatted}"
    );
    fs::write(
        &file,
        source.replace("field(4294967295)", "field(4294967296)"),
    )
    .unwrap();
    let report: Value = serde_json::from_str(&run(dir, "samples src/main.gilt --json", 1)).unwrap();
    let error = &report["diagnostics"][0];
    assert_eq!(error["code"], "type", "{report}");
    assert!(error["message"].as_str().unwrap().contains("4294967295"));
}

#[test]
fn protocol_field_replays_out_of_range_u32_contract_calls() {
    let d = tempfile::tempdir().unwrap();
    let source = "fn read(x: u32) -> u32 ensures result == x; { x }
        fn next(x: uint32) -> bool
            ensures read(x + 1) > x;
        { true }";
    fs::write(d.path().join("field.gilt"), source).unwrap();
    for mode in ["", "--modular"] {
        let report: Value = serde_json::from_str(&run(
            d.path(),
            &format!("prove field.gilt {mode} --json"),
            1,
        ))
        .unwrap();
        let error = &report["diagnostics"][0];
        assert_eq!(error["code"], "argument-range", "{report}");
        assert_eq!(error["counterexample"]["x"], 4294967295_u64);
        assert_eq!(report["functions"][1]["counterexample_replayed"], true);
    }
}

#[test]
fn protocol_field_rejects_combined_u32_codegen_at_first_use() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    let source = "fn field(x: uint32) -> u32 { x }";
    fs::write(dir.join("field.gilt"), source).unwrap();
    review::write(dir, "fn field(x: u32) -> u32 { 0 }");
    for target in ["native --target web", "all"] {
        let report: Value = serde_json::from_str(&run(
            dir,
            &format!("build field.gilt --baseline reviewed.json --target {target} --out app"),
            1,
        ))
        .unwrap();
        let error = &report["diagnostics"][0];
        assert_eq!(error["code"], "unsupported", "{report}");
        assert!(error["message"].as_str().unwrap().contains("u32"));
        assert_eq!(error["start"], source.find("uint32").unwrap());
        assert_eq!(error["end"], source.find("uint32").unwrap() + 6);
        assert!(!dir.join("app").exists());
    }
}

#[test]
#[ignore = "requires GCC and Z3"]
fn protocol_field_accepts_the_full_native_u32_range() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    review::write(dir, "fn field(x: u32) -> u32 { 0 }");
    let args = "build field.gilt --baseline reviewed.json --target native --out app";
    fs::write(
        dir.join("field.gilt"),
        "fn field(x: u16) -> u32 { convert<u32>(x) }",
    )
    .unwrap();
    let report: Value = serde_json::from_str(&run(dir, args, 1)).unwrap();
    assert_eq!(report["diagnostics"][0]["code"], "contract-changed");
    assert!(!dir.join("app").exists());
    fs::write(dir.join("field.gilt"), "fn field(x: uint32) -> u32 { x }").unwrap();
    run(dir, args, 0);
    fs::write(dir.join("input"), "0 0\n0 4294967295\n0 4294967296\n").unwrap();
    let output = Command::new(dir.join("app/program"))
        .stdin(fs::File::open(dir.join("input")).unwrap())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(4));
    assert_eq!(output.stdout, b"0\n4294967295\n");
}

#[test]
fn signed_division_proves_truncation_and_replays_evaluated_traps() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("division.gilt");
    let minimum = "fn minimum(x: i8) -> i8
        requires x == -128;
        ensures result == 0 && x / -1 == 128;
        { if x == -128 { x % -1 } else { x / 0 + x % 0 } }";
    let signs = "fn quotient(a: i8, b: i8) -> i8
        requires (a == -7 || a == 7) && (b == -3 || b == 3);
        ensures result == (if (a < 0) == (b < 0) { 2 } else { -2 });
        { a / b }
        fn remainder(a: i8, b: i8) -> i8
        requires (a == -7 || a == 7) && (b == -3 || b == 3);
        ensures result == (if a < 0 { -1 } else { 1 });
        { a % b }";
    fs::write(&path, format!("{signs}\n{minimum}")).unwrap();
    for (command, mode) in [("check", ""), ("prove", ""), ("prove", "--modular")] {
        let args = format!("{command} division.gilt {mode} --json");
        let report: Value = serde_json::from_str(&run(d.path(), &args, 0)).unwrap();
        assert_eq!(report["functions"].as_array().unwrap().len(), 3);
        for (index, count) in [4, 4, 1].into_iter().enumerate() {
            let function = &report["functions"][index];
            assert_eq!(function["status"], "verified");
            if command == "check" {
                assert_eq!(function["admitted_inputs"], count);
            } else {
                assert_eq!(function["non_vacuity"], "sat");
                assert_eq!(function["counterexample_query"], "unsat");
            }
        }
    }

    for expr in ["x / -1", "x / 0", "x % 0"] {
        let start = minimum.find("x % -1").unwrap();
        let broken = minimum.replace("x % -1", expr);
        fs::write(&path, &broken).unwrap();
        for command in ["check", "prove"] {
            let args = format!("{command} division.gilt --json");
            let report: Value = serde_json::from_str(&run(d.path(), &args, 1)).unwrap();
            let error = &report["diagnostics"][0];
            assert_eq!(error["code"], "arithmetic", "{report}");
            assert_eq!(error["counterexample"]["x"], -128);
            assert_eq!(error["start"], start);
            assert_eq!(error["end"], start + expr.len());
            if command == "prove" {
                assert_eq!(report["functions"][0]["counterexample_replayed"], true);
            }
        }
    }
}

#[test]
fn signed_temperature_proves_guarded_operations() {
    let d = tempfile::tempdir().unwrap();
    let reviewed = "fn adjust(reading: i8, delta: i8) -> i8
        ensures result == (if reading + delta < -128 || reading + delta > 127 { reading } else { reading + delta });
        {
            if delta < 0 && reading < -128 - delta { reading }
            else { if delta > 0 && reading > 127 - delta { reading } else { reading + delta } }
        }
        fn flip(x: i8) -> i8
        ensures result == (if -x > 127 { x } else { -x });
        { if x == -128 { x } else { -x } }
        fn cold(x: i8) -> i8 requires x == -128; ensures result == -127;
        { adjust(x, 1) }";
    fs::write(d.path().join("reviewed.gilt"), reviewed).unwrap();
    run(d.path(), "baseline reviewed.gilt --out reviewed.json", 0);
    let path = d.path().join("adjust.gilt");
    for mode in ["", "--modular"] {
        fs::write(&path, reviewed).unwrap();
        let args = format!("prove adjust.gilt --baseline reviewed.json {mode} --json");
        let report: Value = serde_json::from_str(&run(d.path(), &args, 0)).unwrap();
        let functions = report["functions"].as_array().unwrap();
        assert_eq!(functions.len(), 3);
        for proof in functions {
            assert_eq!(proof["non_vacuity"], "sat");
            assert_eq!(proof["counterexample_query"], "unsat");
        }
        for (guard, lower) in [
            ("delta < 0 && reading < -128 - delta", true),
            ("delta > 0 && reading > 127 - delta", false),
        ] {
            let broken = reviewed.replace(guard, "false");
            fs::write(&path, &broken).unwrap();
            let report: Value = serde_json::from_str(&run(d.path(), &args, 1)).unwrap();
            let error = &report["diagnostics"][0];
            assert_eq!(error["code"], "arithmetic", "{report}");
            assert_eq!(report["functions"][0]["counterexample_replayed"], true);
            let start = broken.rfind("reading + delta").unwrap();
            assert_eq!(error["start"], start);
            assert_eq!(error["end"], start + "reading + delta".len());
            let pair = &error["counterexample"];
            let input = |key: &str| i8::try_from(pair[key].as_i64().unwrap()).unwrap();
            let (reading, delta) = (input("reading"), input("delta"));
            let sum = i16::from(reading) + i16::from(delta);
            assert!(if lower { sum < -128 } else { sum > 127 });
            assert!(
                error["message"]
                    .as_str()
                    .unwrap()
                    .contains(&sum.to_string())
            );
            fs::write(
                &path,
                format!("{broken}\ntest replay {{ adjust({reading}, {delta}) == {reading} }}"),
            )
            .unwrap();
            let replay: Value =
                serde_json::from_str(&run(d.path(), "samples adjust.gilt --json", 1)).unwrap();
            assert_eq!(replay["diagnostics"][0]["code"], "arithmetic");
            assert_eq!(replay["diagnostics"][0]["start"], start);
        }
        fs::write(&path, reviewed.replace("if x == -128", "if false")).unwrap();
        let report: Value = serde_json::from_str(&run(d.path(), &args, 1)).unwrap();
        assert_eq!(report["functions"][1]["counterexample_replayed"], true);
        assert_eq!(report["diagnostics"][0]["counterexample"]["x"], -128);
    }
}

#[test]
fn signed_temperature_project_reports_the_exact_pair() {
    let d = project();
    let source = "fn adjust(reading: i8, delta: i8) -> i8
        requires reading == -128 && delta == -1;
        ensures result == reading;
        { if reading == -128 { reading } else { reading + delta } }";
    for (candidate, exit) in [
        (source.to_owned(), 0),
        (source.replace("if reading == -128", "if false"), 1),
    ] {
        fs::write(d.path().join("src/main.gilt"), candidate).unwrap();
        let args = "--cli-version 2 prove";
        let report = json(d.path(), args, exit);
        assert_stream(d.path(), args, exit, &report);
        let human = run(d.path(), args, exit);
        if exit == 1 {
            let rows = report["results"].as_array().unwrap();
            let error = &rows.iter().find(|r| r["phase"] == "diagnostic").unwrap()["diagnostic"];
            assert_eq!(error["counterexample"]["reading"], "-128");
            assert_eq!(error["counterexample"]["delta"], "-1");
            assert!(
                human.contains("reading + delta") && human.contains("-128"),
                "{human}"
            );
        }
    }
}

#[test]
fn signed_temperature_preserves_negative_fields_and_payloads() {
    let d = tempfile::tempdir().unwrap();
    let source = "record Sensor { reading: i8 }
        fn read(s: Sensor) -> i8 requires s.reading == -128; ensures result == -128; { s.reading }
        fn extract(t: Option<i8>) -> i8
        requires match t { None => false, Some(n) => n == -128 }; ensures result == -128;
        { match t { Some(x) => x, None => 0 } }
        fn warm(t: Option<i8>) -> bool
        requires match t { None => false, Some(n) => n == 127 }; { true }
        fn encode(x: i8) -> Option<i8>
        ensures match result { None => false, Some(n) => n == x }; { Some(x) }";
    fs::write(d.path().join("sensor.gilt"), source).unwrap();
    run(d.path(), "prove sensor.gilt --json", 0);
    run(d.path(), "prove sensor.gilt --modular --json", 0);
}

#[test]
fn signed_ranges_require_proof_for_wide_inputs_and_replay_both_endpoints() {
    let d = project();
    let dir = d.path();
    let file = dir.join("src/main.gilt");
    for (bits, min, max, total) in [
        (
            32,
            i64::from(i32::MIN),
            i64::from(i32::MAX),
            serde_json::json!(usize::try_from(4294967296_u64).ok()),
        ),
        (64, i64::MIN, i64::MAX, Value::Null),
    ] {
        let source = format!(
            "fn flip(x: int{bits}) -> i{bits}
            ensures result == (if x == {min} {{ x }} else {{ -x }});
            {{ if x == {min} {{ x }} else {{ -x }} }}
            test limits {{ flip({min}) == {min} && flip({max}) == -{max} }}"
        );
        fs::write(&file, &source).unwrap();
        run(dir, "samples src/main.gilt", 0);
        for mode in ["", "--modular"] {
            run(dir, &format!("prove src/main.gilt {mode} --json"), 0);
        }
        for requires in ["", "requires x == 0;"] {
            let input = format!("fn read(x: int{bits}) -> i{bits} {requires} {{ x }}");
            fs::write(&file, input).unwrap();
            let report = json(dir, "exhaustive", 3);
            assert_stream(dir, "exhaustive", 3, &report);
            assert_eq!(report["status"], "incomplete");
            assert!(
                report["results"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|r| r["phase"] == "exhaustive"
                        && r.get("total_inputs") == Some(&total)
                        && r["admitted_inputs"] == 0),
                "{report}"
            );
        }
        for (endpoint, expr) in [(min, "-x"), (max, "x + 1")] {
            let faulty = format!("fn fail(x: i{bits}) -> int{bits} {{ {expr} }}");
            fs::write(&file, &faulty).unwrap();
            let report: Value =
                serde_json::from_str(&run(dir, "prove src/main.gilt --json", 1)).unwrap();
            let error = &report["diagnostics"][0];
            assert_eq!(error["code"], "arithmetic", "{report}");
            assert_eq!(error["counterexample"]["x"].as_i64(), Some(endpoint));
            assert_eq!(report["functions"][0]["counterexample_replayed"], true);
            assert_eq!(error["start"], faulty.find(expr).unwrap());
            assert_eq!(error["end"], faulty.find(expr).unwrap() + expr.len());
            let project_report = json(dir, "--cli-version 2 prove", 1);
            assert_stream(dir, "--cli-version 2 prove", 1, &project_report);
            let rows = project_report["results"].as_array().unwrap();
            let diagnostic =
                &rows.iter().find(|r| r["phase"] == "diagnostic").unwrap()["diagnostic"];
            assert_eq!(diagnostic["counterexample"]["x"], endpoint.to_string());
            assert!(run(dir, "--cli-version 2 prove", 1).contains(&endpoint.to_string()));
        }
    }
}

#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[ignore = "requires gcc and z3; CI runs with --include-ignored"]
fn signed_native_c_builds() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let source = "fn widen(x: i8) -> i64 ensures result == x; { convert<i64>(x) }";
    fs::write(
        dir.join("reviewed.gilt"),
        "fn widen(x: i8) -> i64 ensures result == x; { convert<i64>(convert<i16>(x)) }",
    )
    .unwrap();
    run(dir, "baseline reviewed.gilt --out trusted.json", 0);
    let faulty = source.replace("convert<i64>(x)", "0");
    for (kind, path) in [("exe", "program"), ("sharedlib", "libprogram.so")] {
        let args = format!(
            "build read.gilt --baseline trusted.json --backend c --emit {kind} --out {kind}"
        );
        fs::write(dir.join("read.gilt"), &faulty).unwrap();
        let failure: Value = serde_json::from_str(&run(dir, &args, 1)).unwrap();
        assert_eq!(failure["diagnostics"][0]["code"], "postcondition");
        assert_eq!(failure["functions"][0]["counterexample_replayed"], true);
        assert!(!dir.join(kind).exists());

        fs::write(dir.join("read.gilt"), source).unwrap();
        let report: Value = serde_json::from_str(&run(dir, &args, 0)).unwrap();
        assert_eq!(report["source_proof"]["status"], "passed");
        assert_eq!(report["artifacts"][0]["backend"], "c");
        assert!(dir.join(kind).join(path).is_file());
    }
    assert!(dir.join("sharedlib/program.h").is_file());
}

#[test]
fn signed_temperature_rejects_direct_library_exports() {
    for bits in [8, 16, 32, 64] {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let ty = format!("int{bits}");
        let source =
            format!("fn read(x: {ty}) -> i{bits} {{ x }} test cold {{ read(-128) == -128 }}");
        fs::write(dir.join("read.gilt"), &source).unwrap();
        run(
            dir,
            if bits <= 16 {
                "test read.gilt"
            } else {
                "samples read.gilt"
            },
            0,
        );
        review::write(dir, &format!("fn read(x: i{bits}) -> i{bits} {{ 0 }}"));
        let args = "build read.gilt --baseline reviewed.json --target native --backend direct --emit object --out app";
        let report: Value = serde_json::from_str(&run(dir, args, 1)).unwrap();
        let error = &report["diagnostics"][0];
        assert_eq!(error["code"], "unsupported", "{report}");
        assert_eq!(error["start"], source.find(&ty).unwrap());
        assert_eq!(error["end"], source.find(&ty).unwrap() + ty.len());
        assert!(!dir.join("app").exists());
    }
}

#[test]
fn signed_temperature_exhausts_both_inputs_in_mathematical_order() {
    let d = project();
    let dir = d.path();
    let path = dir.join("src/main.gilt");
    let source = "fn adjust(reading: i8, delta: int8) -> i8
        requires reading + delta >= -128 && reading + delta <= 127;
        ensures result == reading + delta;
        { reading + delta }";
    fs::write(&path, source).unwrap();
    let report = json(dir, "exhaustive", 0);
    assert_stream(dir, "exhaustive", 0, &report);
    assert!(
        report["results"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["phase"] == "exhaustive"
                && r["total_inputs"] == 65536
                && r["admitted_inputs"] == 49152),
        "{report}"
    );
    for (guard, reading, delta) in [
        ("reading + delta >= -128 && ", -128, -128),
        (" && reading + delta <= 127", 127, 1),
    ] {
        let faulty = source.replace(guard, "");
        fs::write(&path, &faulty).unwrap();
        let report: Value =
            serde_json::from_str(&run(dir, "check src/main.gilt --json", 1)).unwrap();
        let diagnostic = &report["diagnostics"][0];
        assert_eq!(diagnostic["code"], "arithmetic");
        assert_eq!(diagnostic["counterexample"]["reading"], reading);
        assert_eq!(diagnostic["counterexample"]["delta"], delta);
    }
}

#[test]
fn packet_length_exhausts_the_unsigned_16_bit_domain() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    fs::write(
        dir.join("packet.gilt"),
        "fn packet(uint16: uint16) -> u16 ensures result == uint16; {
            if uint16 < 65535 { uint16 } else { 65535 }
        }
        test u16 { packet(65535) == 65535 && packet(0) == 0 }",
    )
    .unwrap();
    run(dir, "test packet.gilt", 0);
    let report: Value = serde_json::from_str(&run(dir, "check packet.gilt --json", 0)).unwrap();
    assert_eq!(report["functions"][0]["total_inputs"], 65536);
    assert_eq!(report["functions"][0]["admitted_inputs"], 65536);
}

#[test]
fn packet_length_limit_precedes_filtering() {
    let d = project();
    let dir = d.path();
    fs::write(
        dir.join("src/main.gilt"),
        "fn packet(length:u16, flag:bool)->bool requires length == 0; {flag}",
    )
    .unwrap();
    let report = json(dir, "exhaustive", 3);
    assert_stream(dir, "exhaustive", 3, &report);
    assert!(report.to_string().contains("gilt prove"), "{report}");
    let proof = json(dir, "--cli-version 2 prove", 0);
    assert_stream(dir, "--cli-version 2 prove", 0, &proof);
    assert!(
        report["results"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["phase"] == "exhaustive"
                && r["total_inputs"] == 131072
                && r["admitted_inputs"] == 0),
        "{report}"
    );
}

#[test]
fn packet_length_proof_checks_the_increment_and_lifts_the_contract_sum() {
    let d = tempfile::tempdir().unwrap();
    let source = "fn packet(length: uint16) -> u16
        ensures length + 1 <= 65536;
        ensures result == if length == 65535 { length } else { length + 1 };
        { if length == 65535 { length } else { length + 1 } }";
    let file = d.path().join("packet.gilt");
    fs::write(&file, source).unwrap();
    run(d.path(), "baseline packet.gilt --out reviewed.json", 0);
    let broken = source.replace(
        "if length == 65535 { length } else { length + 1 } }",
        "length + 1 }",
    );
    fs::write(&file, &broken).unwrap();
    let report: Value = serde_json::from_str(&run(
        d.path(),
        "prove packet.gilt --baseline reviewed.json --json",
        1,
    ))
    .unwrap();
    let error = &report["diagnostics"][0];
    assert_eq!(error["code"], "arithmetic", "{report}");
    let length = error["counterexample"]["length"].as_u64().unwrap();
    assert_eq!(length, 65535);
    assert_eq!(u16::try_from(length).unwrap().checked_add(1), None);
    assert_eq!(error["start"], broken.rfind("length + 1").unwrap());
    assert_eq!(report["functions"][0]["counterexample_replayed"], true);
    fs::write(
        &file,
        format!("{broken}\ntest replay {{ packet({length}) == 65535 }}"),
    )
    .unwrap();
    let replay: Value =
        serde_json::from_str(&run(d.path(), "samples packet.gilt --json", 1)).unwrap();
    assert_eq!(replay["diagnostics"][0]["code"], "arithmetic", "{replay}");
}

#[test]
#[ignore = "requires gcc and z3; CI runs with --include-ignored"]
fn packet_length_native_c_checks_decimal_records() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    let source = include_str!("../examples/packet_length.gilt");
    fs::write(dir.join("packet.gilt"), source).unwrap();
    review::write(
        dir,
        "fn packet_length(length:u16) -> Option<u8>
        ensures match result { None => length > 255, Some(byte) => byte == length }; { None }",
    );
    run(
        dir,
        "build packet.gilt --baseline reviewed.json --target native --backend c --out app",
        0,
    );
    let check = |input: &str, code, replies: &[u8]| {
        let path = dir.join("input");
        fs::write(&path, input).unwrap();
        let output = Command::new(dir.join("app/program"))
            .stdin(fs::File::open(path).unwrap())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(code), "{input:?}");
        assert_eq!(output.stdout, replies, "{input:?}");
    };
    check("0 0\n0 255\n0 256\n0 65535", 0, b"1 0\n1 255\n0 0\n0 0\n");
    check(" \n", 0, b"");
    for bad in [
        "0 65536",
        "0 -1",
        "0 18446744073709551616",
        "0 1x",
        "0",
        "x",
    ] {
        check(&format!("0 42\n{bad}"), 4, b"1 42\n");
    }
    let previous = fs::read(dir.join("app/program")).unwrap();
    let manifest = fs::read(dir.join("app/build.json")).unwrap();
    let mixed = "build packet.gilt --baseline reviewed.json --target native --target web";
    let report: Value = serde_json::from_str(&run(dir, &format!("{mixed} --out next"), 1)).unwrap();
    let error = &report["diagnostics"][0];
    assert_eq!(error["code"], "unsupported", "{report}");
    let length_type = source.find("u16").unwrap();
    assert_eq!(error["start"], length_type);
    assert_eq!(error["end"], length_type + 3);
    assert!(!dir.join("next").exists());
    run(dir, &format!("{mixed} --out app"), 2);
    assert_eq!(fs::read(dir.join("app/program")).unwrap(), previous);
    assert_eq!(fs::read(dir.join("app/build.json")).unwrap(), manifest);
}

#[test]
fn packet_length_direct_object_identifies_the_first_unsupported_width() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    let source = "fn size(x: u8, y: uint32) -> u8 { x }";
    fs::write(dir.join("size.gilt"), source).unwrap();
    review::write(dir, "fn size(x:u8, y:u32) -> u8 { 0 }");
    let report: Value = serde_json::from_str(&run(
        dir,
        "build size.gilt --baseline reviewed.json --target native --backend direct --emit object --out app",
        1,
    ))
    .unwrap();
    let error = &report["diagnostics"][0];
    assert_eq!(error["code"], "unsupported", "{report}");
    assert_eq!(error["start"], source.find("uint32").unwrap());
    assert_eq!(error["end"], source.find("uint32").unwrap() + 6);
    assert!(!dir.join("app").exists());
}

#[test]
fn packet_length_exports_to_both_modules() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    fs::write(
        dir.join("size.gilt"),
        "fn size(x: uint16) -> u32 { convert<u32>(x) }",
    )
    .unwrap();
    review::write(dir, "fn size(x:u16) -> u32 { 0 }");
    for (out, args) in [
        (
            "verified",
            "build size.gilt --baseline reviewed.json --target web --target wasm",
        ),
        ("runtime", "runtime size.gilt --emit module"),
    ] {
        run(dir, &format!("{args} --out {out}"), 0);
        assert!(dir.join(out).join("program.wasm").is_file());
        assert!(dir.join(out).join("program.mjs").is_file());
    }
}

#[test]
fn packet_length_contract_calls_check_the_final_argument_in_both_proof_modes() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("packet.gilt");
    let source = "fn size(x: u16) -> u16 ensures result == x; { x }
        fn packet(length: uint16) -> bool
            ensures length == 65535 || size(length + 1) > length;
            ensures result == (length < 65535);
        { length < 65535 && length + 1 > length }";
    for mode in ["", "--modular"] {
        let args = format!("prove packet.gilt {mode} --json");
        fs::write(&file, source).unwrap();
        run(d.path(), &args, 0);
        let broken = source.replace("length == 65535 || ", "");
        fs::write(&file, &broken).unwrap();
        let report: Value = serde_json::from_str(&run(d.path(), &args, 1)).unwrap();
        let error = &report["diagnostics"][0];
        assert_eq!(error["code"], "argument-range", "{report}");
        assert_eq!(error["counterexample"]["length"], 65535);
        assert_eq!(error["start"], broken.find("size(length").unwrap());
        assert_eq!(report["functions"][1]["counterexample_replayed"], true);
    }
}

#[test]
fn packet_length_formatting_preserves_shadowed_type_names() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("size.gilt");
    for declaration in ["record u16 { v: bool }", "enum u16 { Small, Large }"] {
        let source = format!(
            "{declaration}\nfn f() -> uint16 {{ 65535 }}
            fn wrap(x: uint16) -> Option<uint16> {{ Some(x) }}
            fn nested() -> Result<Option<uint16>, u16> {{ Ok(Some(65535)) }}
            fn keep(x: u16) -> u16 {{ x }}"
        );
        fs::write(&file, source).unwrap();
        run(d.path(), "check size.gilt", 0);
        run(d.path(), "fmt size.gilt", 0);
        run(d.path(), "check size.gilt", 0);
        run(d.path(), "fmt size.gilt --check", 0);
        let formatted = fs::read_to_string(&file).unwrap();
        assert!(formatted.contains("fn keep(x: u16) -> u16"), "{formatted}");
    }
}

#[test]
fn packet_length_mismatches_identify_both_widths() {
    let d = tempfile::tempdir().unwrap();
    for source in [
        "fn f(x: u16, y: u8) -> u16 { x + y }",
        "fn f(x: u16, y: u8) -> bool { x < y }",
        "fn f(y: u8) -> uint16 { y }",
        "fn size(x: u16) -> u16 { x } fn f(y: u8) -> u16 { size(y) }",
        "fn f(x: u16, y: u8) -> bool { (if true { x } else { y }) == 0 }",
    ] {
        fs::write(d.path().join("size.gilt"), source).unwrap();
        let report: Value =
            serde_json::from_str(&run(d.path(), "check size.gilt --json", 1)).unwrap();
        let error = &report["diagnostics"][0];
        assert_eq!(error["code"], "type", "{report}");
        let start = source.rfind('y').unwrap();
        assert_eq!(error["start"], start, "{error}");
        assert_eq!(error["end"], start + 1, "{error}");
        let message = error["message"].as_str().unwrap();
        assert!(message.contains("expected `u16`, found `u8`"), "{error}");
        assert!(message.contains("0..=65535"), "{error}");
    }
}

#[test]
fn packet_length_literals_obey_their_executable_context() {
    let d = tempfile::tempdir().unwrap();
    for (source, literal, ty, max) in [
        ("fn size() -> u16 { 65536 }", "65536", "u16", "65535"),
        (
            "fn size() -> uint16 { if true { 1 } else { 65536 } }",
            "65536",
            "u16",
            "65535",
        ),
        ("test default { 256 == 256 }", "256", "u8", "255"),
    ] {
        fs::write(d.path().join("size.gilt"), source).unwrap();
        let report: Value =
            serde_json::from_str(&run(d.path(), "check size.gilt --json", 1)).unwrap();
        let error = &report["diagnostics"][0];
        assert_eq!(error["code"], "type");
        let start = error["start"].as_u64().unwrap() as usize;
        let end = error["end"].as_u64().unwrap() as usize;
        assert_eq!(&source[start..end], literal);
        for expected in [ty, literal, max] {
            assert!(
                error["message"].as_str().unwrap().contains(expected),
                "{error}"
            );
        }
    }
}

#[test]
fn integer_aliases_are_contextual() {
    let d = tempfile::tempdir().unwrap();
    let source = "/// Reads a byte from uint8.\nfn byte(uint8:byte)->uint8{uint8}
fn boolean(boolean:bool)->bool{boolean}
fn convert(uint64:Option<uint8>)->byte{match uint64 { Some(byte) => byte, None => 0 }}
fn wide()->Result<uint64,byte>{Ok(1)}
test uint64 {boolean(convert(Some(byte(2)))<3)}";
    let name = "aliases.gilt";
    let path = d.path().join(name);
    fs::write(&path, source).unwrap();
    run(d.path(), &format!("test {name}"), 0);
    let gate = run(d.path(), &format!("fmt {name} --check"), 1);
    assert!(gate.contains("`u64` for `uint64`"), "{gate}");
    assert_eq!(fs::read_to_string(&path).unwrap(), source);
    run(d.path(), &format!("fmt {name}"), 0);
    let formatted = fs::read_to_string(&path).unwrap();
    for expected in [
        "/// Reads a byte from uint8.\nfn byte(uint8: u8) -> u8",
        "fn boolean(boolean: bool) -> bool",
        "fn convert(uint64: Option<u8>) -> u8",
        "Some(byte) => byte",
        "fn wide() -> Result<u64, u8>",
        "test uint64",
    ] {
        assert!(formatted.contains(expected), "{formatted}");
    }
    run(d.path(), &format!("fmt {name} --check"), 0);
    for ty in [
        "boolean",
        "Option<boolean>",
        "Result<byte, boolean>",
        "Byte",
    ] {
        let bad = format!("fn bad(x: {ty}) -> bool {{ true }}");
        fs::write(&path, &bad).unwrap();
        let report: Value =
            serde_json::from_str(&run(d.path(), &format!("check {name} --json"), 1)).unwrap();
        let error = &report["diagnostics"][0];
        assert_eq!(error["code"], "syntax");
        let start = error["start"].as_u64().unwrap() as usize;
        let end = error["end"].as_u64().unwrap() as usize;
        assert_eq!(&bad[start..end], if ty == "Byte" { ty } else { "boolean" });
    }
}

#[test]
fn fmt_check_explains_wide_signed_aliases_in_files_and_projects() {
    let d = project();
    let dir = d.path();
    let file = dir.join("src/main.gilt");
    for bits in [16, 32, 64] {
        let source = format!("fn read(x: int{bits}) -> i{bits}\n{{\n    x\n}}\n");
        fs::write(&file, &source).unwrap();
        for args in ["fmt src/main.gilt --check", "fmt --check"] {
            let gate = run(dir, args, 1);
            assert!(
                gate.contains(&format!("`i{bits}` for `int{bits}`")),
                "{gate}"
            );
            assert_eq!(fs::read_to_string(&file).unwrap(), source);
        }
    }
}

#[test]
fn formatting_and_documentation() {
    let d = project();
    let dir = d.path();
    let file = dir.join("src/main.gilt");
    let source = "//! Byte comparisons.\r\n/// Matches seven.\r\nfn seven(x:u8)->bool{x==7}";
    fs::write(&file, source).unwrap();
    assert!(run(dir, "doc", 0).contains("Matches seven."));
    json(dir, "doc", 0);
    json(dir, "lint", 0);
    json(dir, "lint --deny-warnings", 1);
    json(dir, "lint --deny-comments", 1);
    assert!(run(dir, "fmt --diff", 0).contains("+++ src/main.gilt"));
    json(dir, "fmt --check", 1);
    let other = dir.join("tests/x.gilt");
    fs::write(&other, "// human note\ntest example { true }").unwrap();
    json(dir, "fmt", 1);
    assert_eq!(fs::read_to_string(&file).unwrap(), source);
    fs::remove_file(other).unwrap();
    json(dir, "fmt", 0);
    json(dir, "fmt --check", 0);
    assert!(
        fs::read_to_string(file)
            .unwrap()
            .contains("/// Matches seven.")
    );
}

#[test]
fn incomplete_and_blocked() {
    let d = project();
    let dir = d.path();
    fs::write(dir.join("tests/bad.gilt"), "fn broken(").unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir)
        .args(["verify", "--json"])
        .env("GILT_Z3", dir.join("missing"))
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(3));
    let v: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(v["status"], "incomplete");
    assert!(v.to_string().contains("blocked"));
}

#[test]
fn serial_benchmarks() {
    let d = project();
    let dir = d.path();
    json(dir, "bench --samples 0", 2);
    assert!(run(dir, "bench --samples 0", 2).contains("1..10000"));
    json(dir, "bench --list", 0);
    for engine in ["native", "wasm", "interpreter"] {
        let report = json(
            dir,
            &format!("bench --target {engine} --samples 11 --save {engine}.json"),
            0,
        );
        let row = &report["results"][0];
        assert_eq!(row["warmups_ns"].as_array().unwrap().len(), 5);
        let mut values: Vec<_> = row["samples_ns"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_u64().unwrap())
            .collect();
        assert_eq!(values.len(), 11);
        assert_eq!(row["windows"]["size"], 5);
        for (key, range) in [("first_median_ns", 0..5), ("last_median_ns", 6..11)] {
            values[range.clone()].sort_unstable();
            assert_eq!(row["windows"][key], values[range.start + 2] as f64);
        }
        values.sort_unstable();
        assert_eq!(row["median_ns"], values[5] as f64);
        assert_eq!(row["p95_ns"], values[10]);
        let saved: Value =
            serde_json::from_slice(&fs::read(dir.join(format!("{engine}.json"))).unwrap()).unwrap();
        assert_eq!(
            saved[row["id"].as_str().unwrap()]["warmups_ns"],
            row["warmups_ns"]
        );
    }
    assert!(run(dir, "bench --compare interpreter.json", 0).contains("previous median"));
    let short = json(dir, "bench --samples 1", 0);
    assert!(short["results"][0]["windows"].is_null());
    assert!(run(dir, "bench --samples 100", 0).contains("median of first 50"));
    let mut previous: Value =
        serde_json::from_slice(&fs::read(dir.join("interpreter.json")).unwrap()).unwrap();
    for row in previous.as_object_mut().unwrap().values_mut() {
        row["method"]["version"] = Value::from(1);
    }
    fs::write(dir.join("old.json"), previous.to_string()).unwrap();
    json(dir, "bench --compare old.json", 2);
    json(dir, "bench --compare native.json", 2);
    fs::write(dir.join("benches/byte.gilt"), "test seven { true }").unwrap();
    json(dir, "bench --compare interpreter.json", 2);
    fs::write(dir.join("benches/byte.gilt"), "test seven { false }").unwrap();
    json(dir, "bench --save bad.json", 1);
    assert!(!dir.join("bad.json").exists());
}
