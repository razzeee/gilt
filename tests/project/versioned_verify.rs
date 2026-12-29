use super::*;

const VERIFY: &str = "--cli-version 2 verify --trusted-ref HEAD";
const COMPATIBLE: &str = "--cli-version 2 verify --trusted-ref HEAD --allow-compatible";

fn reviewed_program(source: &str, examples: &str) -> tempfile::TempDir {
    let d = project();
    let dir = d.path();
    let manifest = dir.join("gilt.json");
    let mut m: Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    m["verify"]["denyWarnings"] = false.into();
    fs::write(manifest, m.to_string()).unwrap();
    fs::write(
        dir.join("src/main.gilt"),
        gilt::syntax::format(source).unwrap(),
    )
    .unwrap();
    fs::write(dir.join("expected.gilt"), examples).unwrap();
    let snapshot = gilt::baseline::snapshot(&gilt::syntax::parse(source).unwrap());
    fs::write(
        dir.join("contracts.json"),
        serde_json::json!({"src/main.gilt":snapshot}).to_string(),
    )
    .unwrap();
    commit_review(dir);
    d
}

#[test]
#[ignore = "requires Z3"]
fn reviewed_integer_edits_preserve_the_original_examples_and_contracts() {
    let d = reviewed_program(
        "enum Label { Signed(i16), Unsigned(u16) }
         fn label()->Label {Signed(7)}
         fn read(x:i16)->i16 ensures result == convert<i32>(x); {x}
         fn packet()->Result<i16,u16> {Ok(7)}
         test zero {read(0)==0}",
        "test seven {read(7)==7}",
    );
    let dir = d.path();
    let path = dir.join("src/main.gilt");
    let original = fs::read_to_string(&path).unwrap();
    let trusted = || {
        ["gilt.json", "contracts.json", "expected.gilt"]
            .map(|file| fs::read(dir.join(file)).unwrap())
    };
    let saved = trusted();
    let clean = json(dir, VERIFY, 0);
    assert_stream(dir, VERIFY, 0, &clean);
    for (before, after) in [
        ("x: i16) -> i16", "x: int16) -> int16"),
        ("x: i16) -> i16", "x: u16) -> u16"),
        ("x: i16) -> i16", "x: i8) -> i8"),
        ("convert<i32>", "convert<i64>"),
        ("i16, u16", "u16, i16"),
        ("Signed(i16), Unsigned(u16)", "Unsigned(u16), Signed(i16)"),
    ] {
        let candidate = original.replace(before, after);
        fs::write(&path, &candidate).unwrap();
        let report = json(dir, VERIFY, 1);
        assert_stream(dir, VERIFY, 1, &report);
        let rows = report["results"].as_array().unwrap();
        let has = |phase: &str, status: &str| {
            rows.iter()
                .any(|r| r["phase"] == phase && r["status"] == status)
        };
        assert!(
            rows.iter()
                .any(|r| r["id"] == "expected.gilt::seven" && r["status"] == "passed")
        );
        let alias = after == "x: int16) -> int16";
        assert!(has("baseline", if alias { "passed" } else { "failed" }));
        assert!(has("proof", if alias { "passed" } else { "blocked" }));
        let error = &rows.iter().find(|r| r["status"] == "error").unwrap()["diagnostic"];
        assert_eq!(
            error["code"],
            if alias {
                "format-type"
            } else {
                "contract-changed"
            }
        );
        let start = error["start"].as_u64().unwrap() as usize;
        let end = error["end"].as_u64().unwrap() as usize;
        if alias {
            assert_eq!(&candidate[start..end], "int16");
        } else if before.starts_with("Signed") {
            assert_eq!(&candidate[start..end], "Label");
            assert!(
                error["message"]
                    .as_str()
                    .unwrap()
                    .contains("tag 0: expected `Signed(i16)`, found `Unsigned(u16)`")
            );
        } else {
            assert!(candidate[start..end].contains(after), "{error}");
        }
        assert_eq!(trusted(), saved);
        fs::write(&path, &original).unwrap();
        assert_eq!(json(dir, VERIFY, 0), clean);
    }
}

#[test]
fn integer_aliases_pass_review_but_require_short_formatted_names() {
    let d = reviewed_program(
        "fn echo(x:u8)->u8 ensures result == x; {x} test zero {echo(0) == 0}",
        "test max {echo(255) == 255}",
    );
    let dir = d.path();
    let path = dir.join("src/main.gilt");
    let original = fs::read_to_string(&path).unwrap();
    let aliases = original.replacen("u8", "byte", 1).replace("u8", "uint8");
    fs::write(&path, &aliases).unwrap();
    let text = review(dir, VERIFY, 1);
    assert!(text.contains("passed  baseline"), "{text}");
    assert!(text.contains("failed  fmt"), "{text}");
    assert!(text.contains("`u8` for `byte` and `uint8`"), "{text}");
    assert_eq!(fs::read_to_string(&path).unwrap(), aliases);
    fs::write(&path, original.replace("u8", "u64")).unwrap();
    assert!(run(dir, VERIFY, 1).contains("failed  baseline"));
}

#[test]
fn independent_examples_construct_records_and_locate_callee_errors() {
    let source = "record Item { count:u8 }
        fn more(n:u8)->Item {Item {count:n+1}}
        test zero {more(0).count == 1}";
    for (examples, exit) in [
        ("test expected {more(0) == Item {count:1}}", 0),
        (
            "test boundary {more(0).count == 1 && more(255).count == 0}",
            1,
        ),
        ("test broken {more(0) == Item {count:}}", 1),
        ("record Item {count:u8} test replace {true}", 1),
    ] {
        let safe = source.replace("n+1", "if n == 255 {0} else {n+1}");
        let d = reviewed_program(
            if examples.contains("boundary") {
                source
            } else {
                &safe
            },
            examples,
        );
        for args in ["--cli-version 2 test", VERIFY] {
            let text = review(d.path(), args, exit);
            if examples.contains("boundary") {
                for detail in [
                    "expected.gilt::boundary",
                    "more(255)",
                    "src/main.gilt:",
                    "n + 1",
                ] {
                    assert!(text.contains(detail), "{text}");
                }
                let report = json(d.path(), args, exit);
                let diag = |file: &str| {
                    report["results"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|r| {
                            r["phase"] == "diagnostic" && r["id"] == file && r["status"] == "error"
                        })
                        .unwrap()["diagnostic"]
                        .clone()
                };
                assert_eq!(
                    diag("expected.gilt")["start"],
                    examples.find("more(255)").unwrap()
                );
                assert_eq!(diag("src/main.gilt")["code"], "arithmetic");
            } else if exit == 1 {
                assert!(text.contains("expected.gilt:1:"), "{text}");
            }
        }
    }
}

#[test]
fn unsupported_build_options_fail_before_protected_checks() {
    let d = project();
    let dir = d.path();
    commit_review(dir);
    fs::write(dir.join("src/main.gilt"), "fn broken() -> bool { 7 }").unwrap();
    assert!(run(dir, VERIFY, 1).contains("failed  types"));
    for (flags, reason) in [
        (
            "--target web --require-translation-validation",
            "unsupported executable validation",
        ),
        (
            "--target web --backend direct --require-replay proof",
            "unsupported target",
        ),
        (
            "--target wasm --emit exe --require-replay proof",
            "unsupported target",
        ),
        (
            "--target web --require-replay proof --translation-timeout-ms 2",
            "requires --require-translation-validation",
        ),
        (
            "--target web --require-replay proof --replay-timeout-ms invalid",
            "expected --replay-timeout-ms",
        ),
    ] {
        let args = format!("{VERIFY} --out app {flags}");
        let report = json(dir, &args, 2);
        assert_stream(dir, &args, 2, &report);
        let rows = report["results"].as_array().unwrap();
        assert_eq!(rows.len(), 1, "{report}");
        assert_eq!(rows[0]["phase"], "command");
        let human = run(dir, &args, 2);
        assert!(human.contains(reason), "{human}");
        assert!(human.contains(rows[0]["detail"].as_str().unwrap()));
        assert!(!human.contains("trusted-tree"));
        assert!(!dir.join("app").exists());
    }
}

#[test]
fn protected_build_requires_the_reviewed_certificate() {
    let d = reviewed_program(
        "fn flag(x:bool)->bool ensures result == x; {x} test yes {flag(true)}",
        "test no {!flag(false)}",
    );
    let dir = d.path();
    let args = format!("{VERIFY} src/main.gilt --require-replay proof --out app --target web");
    let text = run(dir, &args, 1);
    assert!(text.contains("failed  certificate-replay"), "{text}");
    assert!(!dir.join("app").exists());
    let contracts: Value =
        serde_json::from_slice(&fs::read(dir.join("contracts.json")).unwrap()).unwrap();
    fs::write(
        dir.join("review.json"),
        contracts["src/main.gilt"].to_string(),
    )
    .unwrap();
    run(
        dir,
        "obligation src/main.gilt --function flag --baseline review.json --generate proof",
        0,
    );
    let report = json(dir, &args, 0);
    let rows = report["results"].as_array().unwrap();
    let row = |phase: &str| rows.iter().find(|r| r["phase"] == phase).unwrap();
    assert_eq!(row("certificate-replay")["status"], "passed");
    assert_eq!(
        row("artifact")["source_sha256"],
        row("reviewed-source")["source_sha256"]
    );
    assert_eq!(row("artifact")["trusted_tree"], row("trusted-tree")["id"]);
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn protected_build_rejects_source_changes_during_review() {
    use std::os::unix::fs::PermissionsExt;
    let d = project();
    let dir = d.path();
    commit_review(dir);
    let args = format!("{VERIFY} --backend direct --require-translation-validation --out app");
    let solver = dir.join("solver");
    fs::write(
        &solver,
        format!(
            "#!/bin/sh\nprintf '\\n' >> src/main.gilt\nexec '{}' \"$@\"\n",
            gilt::symbolic::solver_path()
        ),
    )
    .unwrap();
    fs::set_permissions(&solver, fs::Permissions::from_mode(0o700)).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir)
        .args(args.split_whitespace())
        .env("GILT_Z3", solver)
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(1), "{text}");
    assert!(text.contains("failed  source-changed"), "{text}");
    assert!(!dir.join("app").exists());
    Command::new("git")
        .current_dir(dir)
        .args(["restore", "src/main.gilt"])
        .output()
        .unwrap();
    assert!(run(dir, &args, 0).contains("passed  executable-validation"));
}

#[test]
fn protected_review_proves_step_and_pins_invariant_helpers() {
    let original = "fn initial(s:u8)->bool {s == 0}
        fn valid(s:u8)->bool {s == 0}
        fn invariant(s:u8)->bool {valid(s)}
        fn admitted(s:u8,e:bool)->bool {true}
        fn step(s:u8,e:bool)->u8 {s}
        test first {initial(0)}";
    let d = reviewed_program(original, "test allowed {admitted(0,true)}");
    let dir = d.path();
    for (candidate, exit, detail) in [
        (original.to_string(), 0, "passed  symbolic-induction"),
        (original.replace("{s}", "{1}"), 1, "step-invariant"),
        (
            original.replace("valid(s)", "true"),
            1,
            "protected dependency `invariant`",
        ),
        (
            original.replace(
                "bool {s == 0}\n        fn invariant",
                "bool {true}\n        fn invariant",
            ),
            1,
            "protected dependency `valid`",
        ),
    ] {
        fs::write(
            dir.join("src/main.gilt"),
            gilt::syntax::format(&candidate).unwrap(),
        )
        .unwrap();
        for args in [
            VERIFY,
            "--cli-version 2 verify src/main.gilt --trusted-ref HEAD --allow-compatible",
        ] {
            let output = review(dir, args, exit);
            assert!(output.contains(detail), "{output}");
        }
    }
}

#[test]
fn protected_review_pins_local_types_and_each_constructor_binding() {
    let original = "enum Flag { Choice(bool) }
        record Gate { flag: bool }
        fn Choice(x: bool) -> bool { true }
        fn rule(x: bool) -> bool {
            Choice(x) && (Gate { flag: Choice(x) }.flag == Gate { flag: Choice(true) }.flag)
        }
        fn accept(x: bool) -> bool ensures result == rule(x); { true }
        test yes { accept(true) }";
    let d = reviewed_program(original, "test allowed { accept(true) }");
    let candidate = original
        .replace("flag: bool", "flag: Flag")
        .replace("; { true }", "; { x }");
    fs::write(
        d.path().join("src/main.gilt"),
        gilt::syntax::format(&candidate).unwrap(),
    )
    .unwrap();
    for mode in [VERIFY, COMPATIBLE] {
        assert!(review(d.path(), mode, 1).contains("blocked  proof"));
    }
    let pinned = gilt::baseline::pinned_snapshot(&gilt::syntax::parse(original).unwrap()).unwrap();
    let error = gilt::baseline::compare(
        &gilt::syntax::parse(&candidate).unwrap(),
        &serde_json::to_string(&pinned).unwrap(),
    )
    .unwrap_err();
    assert_eq!(error.code, "dependency-changed");
}

#[test]
fn exact_review_pins_legacy_helpers_even_when_examples_miss_the_change() {
    let original = "fn rule(x:u8)->bool {x == 7}
        fn matches_byte(x:u8)->bool ensures result == rule(x); {rule(x)}
        test seven_case {matches_byte(7)}";
    let d = reviewed_program(original, "test neighbor { !matches_byte(8) }");
    let changed = original.replace("x == 7", "x == 7 || x == 9");
    fs::write(
        d.path().join("src/main.gilt"),
        gilt::syntax::format(&changed).unwrap(),
    )
    .unwrap();
    for mode in [VERIFY, COMPATIBLE] {
        let report = json(d.path(), mode, 1);
        assert!(
            report["results"]
                .as_array()
                .unwrap()
                .iter()
                .any(
                    |r| r["diagnostic"]["code"] == "review-required" && r["diagnostic"]["end"] != 0
                )
        );
    }
}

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
        assert!(text.contains("caller: `matches_byte`"), "{text}");
        assert!(text.contains("blocked  proof"));
        assert_eq!(fs::read_to_string(&contracts).unwrap(), saved);
    }
}

#[test]
fn transfer_review_identifies_the_result_and_its_caller() {
    let d = project();
    let dir = d.path();
    let file = dir.join("src/main.gilt");
    let contracts = dir.join("contracts.json");
    let examples = dir.join("expected.gilt");
    let expected = "test debit { balance_after(100) == 70 }
        test rejected { balance_after(29) == 29 }";
    fs::write(&examples, expected).unwrap();
    let original = "record TransferResult { sender: u64, recipient: u64, accepted: bool }
        fn transfer(sender: u64, recipient: u64, amount: u64, authorized: bool) -> TransferResult
        ensures if authorized && amount > 0 && sender >= amount && recipient <= 18446744073709551615 - amount {
            result.sender == sender - amount && result.recipient == recipient + amount
        } else { result.sender == sender && result.recipient == recipient };
        {
            if authorized && amount != 0 && amount <= sender && amount <= 18446744073709551615 - recipient {
                TransferResult { sender: sender - amount, recipient: recipient + amount, accepted: true }
            } else { TransferResult { sender: sender, recipient: recipient, accepted: false } }
        }
        fn debit(t: TransferResult) -> u64 ensures result == t.sender; { t.sender }
        fn balance_after(sender: u64) -> u64
        ensures result == if sender >= 30 { sender - 30 } else { sender };
        { debit(transfer(sender, 20, 30, true)) }
        test exact { balance_after(30) == 0 }";
    let write = |source: &str| fs::write(&file, gilt::syntax::format(source).unwrap()).unwrap();
    write(original);
    let program = gilt::syntax::parse(original).unwrap();
    let snapshot = gilt::baseline::pinned_snapshot(&program).unwrap();
    let saved = serde_json::json!({"src/main.gilt":snapshot}).to_string();
    fs::write(&contracts, &saved).unwrap();
    commit_review(dir);
    for mode in [VERIFY, COMPATIBLE] {
        write(&original.replace("sender: sender - amount", "sender: sender - (amount + 0)"));
        assert!(review(dir, mode, 0).contains("passed  proof"));
        assert_eq!(fs::read_to_string(&contracts).unwrap(), saved);
        assert_eq!(fs::read_to_string(&examples).unwrap(), expected);
        write(&original.replace("sender: sender - amount", "sender: sender"));
        let faulty = review(dir, mode, 1);
        assert!(faulty.contains("passed  baseline"), "{faulty}");
        assert!(faulty.contains("failed  proof"), "{faulty}");
        assert_eq!(fs::read_to_string(&contracts).unwrap(), saved);
        for (candidate, before, after) in [
            (
                original
                    .replacen("sender: u64", "remaining: u64", 1)
                    .replace("sender: sender", "remaining: sender")
                    .replace(".sender", ".remaining"),
                "sender: u64",
                "remaining: u64",
            ),
            (
                original
                    .replace("accepted: bool", "accepted: u8")
                    .replace("accepted: true", "accepted: 1")
                    .replace("accepted: false", "accepted: 0"),
                "accepted: bool",
                "accepted: u8",
            ),
            (
                original.replacen(
                    "sender: u64, recipient: u64",
                    "recipient: u64, sender: u64",
                    1,
                ),
                "sender: u64",
                "recipient: u64",
            ),
            (
                original.replace("TransferResult", "Receipt"),
                "TransferResult",
                "Receipt",
            ),
        ] {
            write(&candidate);
            let text = review(dir, mode, 1);
            for detail in [
                before,
                after,
                "`transfer`",
                "caller: `balance_after`",
                "passed  test  expected.gilt::debit",
                "passed  test  expected.gilt::rejected",
                "failed  baseline",
                "blocked  proof",
            ] {
                assert!(text.contains(detail), "{text}");
            }
            assert_eq!(fs::read_to_string(&contracts).unwrap(), saved);
            assert_eq!(fs::read_to_string(&examples).unwrap(), expected);
        }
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
    assert_eq!(row["comparison"]["inputs"]["x"], "9");
    assert_eq!(row["comparison"]["result"], true);
    let diagnostic = &report["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["diagnostic"]["code"] == "review-required")
        .unwrap()["diagnostic"];
    let start = diagnostic["start"].as_u64().unwrap() as usize;
    let end = diagnostic["end"].as_u64().unwrap() as usize;
    let candidate = fs::read_to_string(&file).unwrap();
    assert!(candidate[start..end].contains("x == 9"));
    assert!(!candidate[start..end].contains("fn matches_byte"));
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
    assert_stream(dir, args, exit, &report);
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
