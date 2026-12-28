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
fn unsupported_policy_has_no_counterexample_and_cannot_pass() {
    let output = history(&POLICY.replace("keep_active", "other"), &["--jsonl"], 1);
    let report: serde_json::Value = serde_json::from_str(&output).unwrap();
    assert_eq!(report["status"], "incomplete");
    assert_eq!(report["exit"], 1);
    assert_eq!(report["history"], serde_json::json!([]));
    assert_eq!(report["depth_cutoffs"], 0);
}
