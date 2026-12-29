use std::process::Command;

const POLICY: &str = include_str!("../examples/search-history.gilt");

fn history(source: &str, options: &[&str], exit: i32) -> String {
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .arg("history")
        .arg(file.path())
        .args(options)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(exit), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn stale_response_cannot_publish_or_clear_the_new_request() {
    for (condition, replacement, failure) in [
        ("active && (ticket == epoch)", "active", "publish"),
        ("active && (ticket != epoch)", "false", "keep_active"),
    ] {
        let faulty = POLICY.replace(condition, replacement);
        let output = history(&faulty, &["--json"], 1);
        let report: serde_json::Value = serde_json::from_str(&output).unwrap();
        assert_eq!(report["status"], "failed");
        assert_eq!(
            report["history"],
            serde_json::json!(["start 1", "cancel 1", "start 2", "respond 1"])
        );
        assert!(
            report["diagnostic"]["message"]
                .as_str()
                .unwrap()
                .contains(failure)
        );
        let text = history(&faulty, &[], 1);
        assert!(text.contains("start 1, cancel 1, start 2, respond 1"));
        assert!(text.contains(failure));
    }
}

#[test]
fn correct_policy_covers_six_histories_through_four_events() {
    for mode in ["--json", "--jsonl"] {
        let output = history(POLICY, &[mode], 0);
        let report: serde_json::Value = serde_json::from_str(&output).unwrap();
        assert_eq!(report["event"], "summary");
        assert_eq!(report["exit"], 0);
        assert_eq!(report["status"], "passed");
        assert_eq!(report["depth"], 4);
        assert_eq!(report["depth_cutoffs"], 6);
        assert_eq!(report["event_domains"].as_array().unwrap().len(), 3);
    }
    let text = history(POLICY, &[], 0);
    for term in [
        "bounded",
        "depth 4",
        "6 depth cutoffs",
        "start",
        "cancel",
        "respond",
        "passed",
    ] {
        assert!(text.contains(term), "{text}");
    }
}

#[test]
fn each_history_decision_shares_one_string_budget_with_its_precondition() {
    let policy = |suffix: &str| {
        format!(
            r#"
            fn chunk() -> string {{ "{}" }}
            fn publish(epoch: u64, active: bool, ticket: u64) -> bool
                requires (chunk() + chunk()).utf8_bytes == 524288;
            {{
                (chunk() + chunk()).utf8_bytes == 524288 &&
                ("{suffix}" + "").utf8_bytes <= 1 && active && ticket == epoch
            }}
            fn keep_active(epoch: u64, active: bool, ticket: u64) -> bool {{
                (chunk() + chunk()).utf8_bytes == 524288 && active && ticket != epoch
            }}
            "#,
            "x".repeat(256 * 1024)
        )
    };
    let source = policy("x");
    let output = history(&source, &["--json"], 1);
    let report: serde_json::Value = serde_json::from_str(&output).unwrap();
    assert_eq!(report["status"], "incomplete");
    let error = &report["diagnostic"];
    assert_eq!(error["code"], "execution-limit");
    assert_eq!(error["counterexample"]["ticket"], 1);
    assert_eq!(error["start"], source.find(r#"("x" + "")"#).unwrap());

    let output = history(&policy(""), &["--jsonl"], 0);
    let report: serde_json::Value = serde_json::from_str(&output).unwrap();
    assert_eq!(report["depth_cutoffs"], 6);
}

#[test]
fn unsupported_policy_has_no_counterexample_and_cannot_pass() {
    let output = history(&POLICY.replace("keep_active", "other"), &["--jsonl"], 1);
    let report: serde_json::Value = serde_json::from_str(&output).unwrap();
    assert_eq!(report["status"], "incomplete");
    assert_eq!(report["exit"], 1);
    assert_eq!(report["history"], serde_json::json!([]));
    assert_eq!(report["depth_cutoffs"], 0);
}
