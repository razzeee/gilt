use super::{Value, fs, json, project, run};

#[test]
fn standalone_examples_keep_legacy_enumeration_opt_in_for_v2() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    fs::write(
        dir.join("id.proof"),
        "fn id(x:u8)->u8 ensures result == x; { 0 } test zero { id(0)==0 }",
    )
    .unwrap();
    fs::write(dir.join("cases.gilt"), "test one { id(1)==1 }").unwrap();
    run(dir, "test id.proof", 1);
    run(dir, "exhaustive id.proof", 1);
    json(dir, "--cli-version 2 test id.proof", 0);
    let args = "--cli-version 2 test id.proof --examples cases.gilt";
    let text = run(dir, args, 1);
    assert!(text.contains("failed  test  cases.gilt::one"));
    assert!(text.contains("postcondition of `id` does not hold"));
    assert!(text.contains("id(1)==1"));
    json(dir, "--cli-version 2 test id.proof --examples id.proof", 2);
    let project = project();
    let invalid = json(
        project.path(),
        "--cli-version 2 test --examples expected.gilt",
        2,
    );
    assert_eq!(invalid["results"].as_array().unwrap().len(), 1);
}

#[test]
fn selected_examples_run_without_enumeration_or_baselines() {
    let d = project();
    let dir = d.path();
    fs::remove_file(dir.join("contracts.json")).unwrap();
    fs::write(
        dir.join("src/main.gilt"),
        "fn matches_byte(x:u8)->bool { x == 6 } test seven { matches_byte(7) }",
    )
    .unwrap();
    for path in ["", "src/main.gilt"] {
        let cmd = format!("--cli-version 2 test {path} --exact expected.gilt::upper_neighbor");
        let text = run(dir, &cmd, 0);
        assert!(text.contains("passed  test  expected.gilt::upper_neighbor"));
        assert!(!text.contains("::seven"));
        assert!(text.contains("0 selected, 0 failed, 1 filtered out"));
        assert!(text.contains("1 selected, 0 failed, 2 filtered out"));
        assert!(run(dir, &format!("{cmd} --jsonl"), 0).contains("\"exit\":0"));
        json(dir, &cmd, 0);
        json(dir, &format!("{cmd} --filter seven"), 2);
    }
    json(dir, "--cli-version 2 test --filter nonexistent", 1);
    assert!(!dir.join(".gilt/failed.json").exists());
}

#[test]
fn examples_report_both_failures_and_counts_at_either_scope() {
    let d = project();
    let dir = d.path();
    fs::write(dir.join("src/other.proof"), "test other { true }").unwrap();
    fs::write(
        dir.join("src/main.gilt"),
        "fn matches_byte(x:u8)->bool { x == 6 } test seven { matches_byte(7) }",
    )
    .unwrap();
    for (args, scope, total) in [
        ("test src/main.gilt --cli-version 2", "file", 1),
        ("--cli-version 2 test", "project", 2),
    ] {
        let report = json(dir, args, 1);
        let rows = report["results"].as_array().unwrap();
        let human = run(dir, args, 1);
        let stream = run(dir, &format!("{args} --jsonl"), 1);
        let events: Vec<Value> = stream
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(events.last().unwrap()["exit"], 1);
        assert_eq!(
            events
                .iter()
                .filter_map(|e| e.get("result"))
                .collect::<Vec<_>>(),
            rows.iter().collect::<Vec<_>>()
        );
        assert!(human.contains(&format!("scope  {scope}")));
        assert!(human.contains("policy  examples"));
        assert_eq!(human.contains("src/other.proof"), scope == "project");
        for (kind, selected, failed) in [("source", total, 1), ("independent", 3, 2)] {
            let summary = rows
                .iter()
                .find(|r| r["phase"] == "examples" && r["id"] == kind)
                .unwrap();
            assert_eq!(summary["selected"], selected);
            assert_eq!(summary["failed"], failed);
            assert!(human.contains(&format!("{selected} selected, {failed} failed")));
        }
        for (id, status) in [
            ("src/main.gilt::seven", "failed"),
            ("expected.gilt::lower_neighbor", "failed"),
            ("expected.gilt::upper_neighbor", "passed"),
            ("expected.gilt::exact", "failed"),
        ] {
            assert!(
                rows.iter()
                    .any(|r| r["phase"] == "test" && r["id"] == id && r["status"] == status)
            );
            assert!(human.contains(&format!("{status}  test  {id}")));
        }
        let errors: Vec<_> = rows.iter().filter(|r| r["phase"] == "diagnostic").collect();
        assert_eq!(errors.len(), 3);
        for error in errors {
            assert!(human.contains(error["diagnostic"]["message"].as_str().unwrap()));
        }
    }
}
