use super::*;

const POLICY: &str = "if amount <= balance { balance - amount } else { balance }";

#[test]
fn nested_witnesses_preserve_u64_precision() {
    let d = project();
    fs::write(
        d.path().join("src/main.gilt"),
        "record Item { count: u64 }
        fn more(item:Item)->u64 {item.count + 1}",
    )
    .unwrap();
    let args = "--cli-version 2 prove";
    let report = json(d.path(), args, 1);
    let stream = run(d.path(), &format!("{args} --jsonl"), 1);
    for text in [report.to_string(), stream] {
        assert!(
            text.contains("\"count\":\"18446744073709551615\""),
            "{text}"
        );
    }
}

#[cfg(unix)]
#[test]
fn unknown_build_proof_is_incomplete_in_each_format() {
    use std::os::unix::fs::PermissionsExt;
    let d = project();
    let dir = d.path();
    run(dir, "baseline src/main.gilt --out reviewed.json", 0);
    let solver = dir.join("solver");
    fs::write(&solver,"#!/bin/sh\nif [ \"$1\" = -version ]; then echo 'Z3 version fixture'; else cat >/dev/null; echo sat; echo unknown; fi\n").unwrap();
    fs::set_permissions(&solver, fs::Permissions::from_mode(0o700)).unwrap();
    for selection in ["", "src/main.gilt --baseline reviewed.json"] {
        for format in ["", "--json", "--jsonl"] {
            let result = Command::new(env!("CARGO_BIN_EXE_gilt"))
                .current_dir(dir)
                .args(
                    format!("--cli-version 2 build {selection} --out app {format}")
                        .split_whitespace(),
                )
                .env("GILT_Z3", &solver)
                .output()
                .unwrap();
            let text = String::from_utf8(result.stdout).unwrap();
            assert_eq!(result.status.code(), Some(3), "{text}");
            assert!(text.contains("solver returned unknown"), "{text}");
            if format.is_empty() {
                assert!(text.contains("incomplete  source-proof"), "{text}");
            } else {
                let events: Vec<Value> = text
                    .lines()
                    .map(|line| serde_json::from_str(line).unwrap())
                    .collect();
                let rows = events[0]["results"]
                    .as_array()
                    .cloned()
                    .unwrap_or_else(|| events.iter().map(|e| e["result"].clone()).collect());
                assert!(
                    rows.iter()
                        .any(|r| r["phase"] == "source-proof" && r["status"] == "incomplete")
                );
            }
            assert!(!dir.join("app").exists());
        }
    }
}

#[cfg(unix)]
#[test]
fn solver_errors_and_unknown_answers_never_pass() {
    use std::os::unix::fs::PermissionsExt;

    let d = project();
    let solver = d.path().join("solver");
    for (response, reason) in [
        ("echo sat; echo unknown", "solver returned unknown"),
        ("echo timeout >&2; exit 1", "solver failed: timeout"),
    ] {
        fs::write(&solver, format!(
            "#!/bin/sh\nif [ \"$1\" = -version ]; then echo 'Z3 version fixture'; else cat >/dev/null; {response}; fi\n"
        )).unwrap();
        fs::set_permissions(&solver, fs::Permissions::from_mode(0o700)).unwrap();
        for format in ["", "--json", "--jsonl"] {
            let result = Command::new(env!("CARGO_BIN_EXE_gilt"))
                .current_dir(d.path())
                .args(["--cli-version", "2", "prove", "src/main.gilt"])
                .args(format.split_whitespace())
                .env("GILT_Z3", &solver)
                .output()
                .unwrap();
            let text = String::from_utf8(result.stdout).unwrap();
            assert_eq!(result.status.code(), Some(3), "{text}");
            assert!(text.contains(reason), "{text}");
            if format.is_empty() {
                assert!(text.contains("incomplete  proof  src/main.gilt"));
                assert!(text.contains("prove: incomplete"));
            } else {
                let summary: Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
                assert_eq!(summary["status"], "incomplete");
                assert_eq!(summary["exit"], 3);
            }
        }
    }
}

#[test]
fn withdrawal_proof_excludes_examples_and_replays_violations() {
    let d = project();
    let dir = d.path();
    for (body, exit) in [(POLICY, 0), ("0", 1)] {
        let source = format!(
            "fn debit(balance:u64, amount:u64)->u64
                ensures result == ({POLICY});
                {{ {body} }}
             test wrong {{ debit(100,30) == 1 }}"
        );
        fs::write(dir.join("src/debit.gilt"), &source).unwrap();
        for (args, scope) in [
            ("prove src/debit.gilt --cli-version 2", "file"),
            ("--cli-version 2 prove", "project"),
        ] {
            let report = json(dir, args, exit);
            let rows = report["results"].as_array().unwrap();
            let human = run(dir, args, exit);
            let stream = run(dir, &format!("{args} --jsonl"), exit);
            let mut events: Vec<Value> = stream
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
            assert_eq!(events.pop().unwrap()["exit"], exit);
            assert_eq!(
                events.iter().map(|e| &e["result"]).collect::<Vec<_>>(),
                rows.iter().collect::<Vec<_>>()
            );
            assert!(human.contains(&format!("scope  {scope}")));
            assert_eq!(human.contains("src/main.gilt"), scope == "project");
            assert!(human.contains("skipped  examples"));
            assert!(human.contains(POLICY));
            let f = rows
                .iter()
                .find(|r| r["id"] == "src/debit.gilt::debit")
                .unwrap();
            assert_eq!(f["non_vacuity"], "sat");
            if exit == 0 {
                assert_eq!(f["status"], "verified");
                assert_eq!(f["counterexample_query"], "unsat");
            } else {
                assert_eq!(f["status"], "failed");
                assert_eq!(f["counterexample_replayed"], true);
                let error =
                    &rows.iter().find(|r| r["phase"] == "diagnostic").unwrap()["diagnostic"];
                assert_eq!(error["code"], "postcondition");
                let start = error["start"].as_u64().unwrap() as usize;
                let end = error["end"].as_u64().unwrap() as usize;
                assert!(source[start..end].contains(POLICY));
                let input = |key: &str| {
                    error["counterexample"][key]
                        .as_str()
                        .unwrap()
                        .parse::<u64>()
                        .unwrap()
                };
                let (balance, amount) = (input("balance"), input("amount"));
                assert_ne!(balance.checked_sub(amount).unwrap_or(balance), 0);
                assert!(human.contains("counterexample:"));
            }
        }
    }
}

#[test]
fn recursive_precondition_leaves_proof_incomplete() {
    let d = project();
    fs::write(
        d.path().join("src/main.gilt"),
        "fn down(n:u8)->u8 ensures result==0; decreases n; {if n==0 {n} else {down(n-1)}}
         fn id(n:u8)->u8 requires down(n)==0; ensures result==n; {n}",
    )
    .unwrap();
    let args = "--cli-version 2 prove";
    let report = json(d.path(), args, 3);
    for (phase, id, status) in [
        ("function", "src/main.gilt::down", "verified"),
        ("function", "src/main.gilt::id", "incomplete"),
        ("proof", "src/main.gilt", "incomplete"),
    ] {
        assert!(
            report["results"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["phase"] == phase && r["id"] == id && r["status"] == status),
            "{report}"
        );
    }
    for suffix in ["", " --jsonl"] {
        let text = run(d.path(), &format!("{args}{suffix}"), 3);
        assert!(text.contains("preconditions cannot depend on a recursive function"));
        assert!(text.contains("incomplete"));
    }
}
