use super::*;

const VERIFY: &str = "--cli-version 2 verify --trusted-ref HEAD";

#[test]
fn protected_review_reports_each_required_failure() {
    let d = project();
    let dir = d.path();
    let manifest = dir.join("gilt.json");
    let mut m: Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    m["lint"] = serde_json::json!({"denyComments":true});
    fs::write(manifest, m.to_string()).unwrap();
    commit_review(dir);
    let file = dir.join("src/main.gilt");
    let original = fs::read_to_string(&file).unwrap();
    for (candidate, failure) in [
        (format!("{original}\n"), "failed  fmt"),
        (format!("/// Matches seven.\n{original}"), "failed  lint"),
        (
            original.replace("matches_byte(7)", "matches_byte(true)"),
            "failed  types",
        ),
        (
            original.replace("matches_byte(7)", "matches_byte(8)"),
            "failed  test  src/main.gilt::seven",
        ),
    ] {
        fs::write(&file, candidate).unwrap();
        let text = review(dir, VERIFY, 1);
        assert!(text.contains(failure), "{text}");
    }
    let broken = original.replace("    (x == 7)\n", "    true\n");
    fs::write(&file, broken).unwrap();
    let text = review(dir, VERIFY, 1);
    assert!(
        text.contains("failed  test  expected.gilt::lower_neighbor"),
        "{text}"
    );
    assert!(text.contains("failed  proof  src/main.gilt"));
}

#[test]
fn protected_review_requires_both_kinds_of_examples() {
    let d = project();
    let dir = d.path();
    let manifest = dir.join("gilt.json");
    let mut m: Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    m["verify"].as_object_mut().unwrap().remove("examples");
    fs::write(manifest, m.to_string()).unwrap();
    commit_review(dir);
    assert!(review(dir, VERIFY, 1).contains("failed  missing-trusted-examples"));
    let file = dir.join("src/main.gilt");
    let original = fs::read_to_string(&file).unwrap();
    let (function, _) = original.split_once("test seven").unwrap();
    fs::write(file, gilt::syntax::format(function).unwrap()).unwrap();
    assert!(review(dir, VERIFY, 1).contains("failed  missing-source-examples"));
}

#[test]
fn protected_review_requires_an_independent_revision() {
    let d = project();
    let dir = d.path();
    commit_review(dir);
    for path in ["src/main.gilt", ""] {
        let text = review(dir, &format!("--cli-version 2 verify {path}"), 2);
        assert!(text.contains("--trusted-ref"));
    }
    let file = dir.join("src/main.gilt");
    let original = fs::read_to_string(&file).unwrap();
    let changed = original.replace("x == 7", "(x == 7 || x == 9)");
    fs::write(&file, gilt::syntax::format(&changed).unwrap()).unwrap();
    json(dir, "--cli-version 2 prove", 0);
    json(dir, "--cli-version 2 test", 0);
    let text = review(dir, VERIFY, 1);
    assert!(text.contains("contract-changed"), "{text}");
    assert!(text.contains("blocked  proof"));
    let contracts = dir.join("contracts.json");
    let saved = fs::read_to_string(&contracts).unwrap();
    fs::write(&contracts, saved.replace("x == 7", "x == 9")).unwrap();
    assert!(review(dir, VERIFY, 2).contains("trusted input changed"));
}

fn review(dir: &Path, args: &str, exit: i32) -> String {
    let report = json(dir, args, exit);
    let human = run(dir, args, exit);
    let stream = run(dir, &format!("{args} --jsonl"), exit);
    let mut events: Vec<Value> = stream
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(events.pop().unwrap()["exit"], exit);
    assert_eq!(
        events.iter().map(|e| &e["result"]).collect::<Vec<_>>(),
        report["results"]
            .as_array()
            .unwrap()
            .iter()
            .collect::<Vec<_>>()
    );
    for row in report["results"].as_array().unwrap() {
        if row["phase"] != "diagnostic" {
            let line = ["status", "phase", "id"]
                .map(|key| row[key].as_str().unwrap())
                .join("  ");
            assert!(human.contains(&line), "{human}");
        }
    }
    human
}

#[test]
fn protected_review_reports_selected_sources_and_required_checks() {
    let d = project();
    let dir = d.path();
    commit_review(dir);
    for (path, scope) in [("", "project"), ("src/main.gilt", "file")] {
        let text = review(dir, &format!("{VERIFY} {path}"), 0);
        assert!(text.contains(&format!("selected  scope  {scope}")));
        assert_eq!(text.matches("selected  scope").count(), 1);
        for phase in ["fmt", "types", "lint", "baseline"] {
            assert!(text.contains(&format!("passed  {phase}  src/main.gilt")));
        }
        for evidence in [
            "selected  trusted-tree",
            "selected  source  src/main.gilt",
            "passed  test  src/main.gilt::seven",
            "passed  test  expected.gilt::exact",
            "verified  function  src/main.gilt::matches_byte",
            "skipped  exhaustive",
            "skipped  certificate",
            "skipped  executable",
        ] {
            assert!(text.contains(evidence), "{text}");
        }
    }
}
