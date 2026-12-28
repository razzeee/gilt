use super::*;

const VERIFY: &str = "--cli-version 2 verify --trusted-ref HEAD";
const COMPATIBLE: &str = "--cli-version 2 verify --trusted-ref HEAD --allow-compatible";

#[test]
fn protected_review_checks_layouts_even_when_callers_still_pass() {
    let d = project();
    let dir = d.path();
    let file = dir.join("src/main.gilt");
    let original = "record Item { id: u8, active: bool }
        fn item(x: u8) -> Item ensures result.id == x;
        { Item { id: x, active: true } }
        fn matches_byte(x: u8) -> bool ensures result == (x == 7); { item(x).id == 7 }
        test seven_case { matches_byte(7) }";
    fs::write(&file, gilt::syntax::format(original).unwrap()).unwrap();
    run(
        dir,
        "baseline src/main.gilt --pin-dependencies --out reviewed.json",
        0,
    );
    let snapshot: Value =
        serde_json::from_slice(&fs::read(dir.join("reviewed.json")).unwrap()).unwrap();
    let saved = serde_json::json!({"src/main.gilt":snapshot}).to_string();
    let contracts = dir.join("contracts.json");
    fs::write(&contracts, &saved).unwrap();
    commit_review(dir);
    for mode in [VERIFY, COMPATIBLE] {
        let body = original.replace("id: x", "id: x + 0");
        fs::write(&file, gilt::syntax::format(&body).unwrap()).unwrap();
        assert!(review(dir, mode, 0).contains("passed  proof"));
        let swapped = original.replace("id: u8, active: bool", "active: bool, id: u8");
        fs::write(&file, gilt::syntax::format(&swapped).unwrap()).unwrap();
        let text = review(dir, mode, 1);
        assert!(text.contains("Item") && text.contains("id: u8"), "{text}");
        assert!(text.contains("blocked  proof"));
        assert_eq!(fs::read_to_string(&contracts).unwrap(), saved);
    }
}

#[test]
fn compatible_review_requires_evidence_for_each_changed_promise() {
    let d = project();
    let dir = d.path();
    commit_review(dir);
    let file = dir.join("src/main.gilt");
    let contracts = dir.join("contracts.json");
    let saved = fs::read(&contracts).unwrap();
    let original = fs::read_to_string(&file).unwrap();
    for (candidate, failure) in [
        (original.replace("u8", "u64"), "signature"),
        (
            original.replace("ensures", "requires x != 0; ensures"),
            "lost-input",
        ),
        (
            original.replacen("x == 7", "missing(x)", 1),
            "failed  types",
        ),
    ] {
        fs::write(&file, gilt::syntax::format(&candidate).unwrap()).unwrap();
        let text = review(dir, COMPATIBLE, 1);
        assert!(text.contains(failure), "{text}");
        assert!(text.contains("blocked  proof"));
        assert_eq!(fs::read(&contracts).unwrap(), saved);
    }
    let weaker = original.replace("ensures", "ensures x == 9 ||");
    fs::write(&file, gilt::syntax::format(&weaker).unwrap()).unwrap();
    let report = json(dir, COMPATIBLE, 1);
    let row = report["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["phase"] == "comparison")
        .unwrap();
    assert_eq!(row["status"], "new-result");
    assert_eq!(row["comparison"]["inputs"]["x"], 9);
    assert_eq!(row["comparison"]["result"], true);
    let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir)
        .args(COMPATIBLE.split_whitespace())
        .env("GILT_Z3", dir.join("missing-solver"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(3));
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("incomplete  comparison")
    );
    assert_eq!(fs::read(&contracts).unwrap(), saved);
}

#[test]
fn compatible_review_protects_transitive_definitions_even_with_legacy_snapshots() {
    let d = project();
    let dir = d.path();
    let file = dir.join("src/main.gilt");
    let contracts = dir.join("contracts.json");
    let original = "fn is_seven(x:u8)->bool ensures result == (x == 7); {x == 7}
        fn rule(x:u8)->bool ensures result == (x == 7); {is_seven(x)}
        fn matches_byte(x:u8)->bool ensures result == rule(x); {x == 7}
        test seven_case {matches_byte(7)}";
    fs::write(&file, gilt::syntax::format(original).unwrap()).unwrap();
    let snapshot = gilt::baseline::snapshot(&gilt::syntax::parse(original).unwrap());
    let saved = serde_json::json!({"src/main.gilt":snapshot}).to_string();
    fs::write(&contracts, &saved).unwrap();
    commit_review(dir);
    for candidate in [
        original.replacen("{x == 7}", "{7 == x}", 1),
        original.replacen("result == (x == 7)", "(x == 7) == result", 1),
        original.replace("result == rule(x)", "result == (x == 7)"),
    ] {
        fs::write(&file, gilt::syntax::format(&candidate).unwrap()).unwrap();
        let text = review(dir, COMPATIBLE, 1);
        assert!(text.contains("review-required"), "{text}");
        assert!(text.contains("blocked  proof"));
        assert_eq!(fs::read_to_string(&contracts).unwrap(), saved);
    }
}

#[test]
fn compatible_review_still_proves_the_body_and_caller() {
    let d = project();
    let dir = d.path();
    let file = dir.join("src/main.gilt");
    let contracts = dir.join("contracts.json");
    let original = "fn seven(x:u8)->bool ensures result == (x == 7); {x == 7}
        fn matches_byte(x:u8)->bool ensures result == (x == 7); {seven(x)}
        test seven_case {matches_byte(7)}";
    fs::write(&file, gilt::syntax::format(original).unwrap()).unwrap();
    let snapshot = gilt::baseline::snapshot(&gilt::syntax::parse(original).unwrap());
    let saved = serde_json::json!({"src/main.gilt":snapshot}).to_string();
    fs::write(&contracts, &saved).unwrap();
    commit_review(dir);
    let rewrite = original.replacen("result == (x == 7)", "(7 == x) == result", 1);
    fs::write(&file, gilt::syntax::format(&rewrite).unwrap()).unwrap();
    assert!(review(dir, VERIFY, 1).contains("contract-changed"));
    let text = review(dir, COMPATIBLE, 0);
    assert!(
        text.contains("equivalent  comparison  src/main.gilt::seven"),
        "{text}"
    );
    assert!(text.contains("passed  proof  src/main.gilt"));
    assert_eq!(fs::read_to_string(&contracts).unwrap(), saved);
    for (body, name) in [("x == 7", "seven"), ("seven(x)", "matches_byte")] {
        let bad = rewrite.replace(&format!("{{{body}}}"), "{x == 7 || x == 9}");
        fs::write(&file, gilt::syntax::format(&bad).unwrap()).unwrap();
        let text = review(dir, COMPATIBLE, 1);
        assert!(text.contains("passed  baseline"));
        assert!(
            text.contains(&format!("failed  function  src/main.gilt::{name}")),
            "{text}"
        );
        assert_eq!(fs::read_to_string(&contracts).unwrap(), saved);
    }
}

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
