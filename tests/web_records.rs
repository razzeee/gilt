use gilt::{symbolic, web};
use std::{fs, process::Command};
mod browser;

const SOURCE: &str = include_str!("../examples/browser-search/transitions.vts");
const PAIR: &str = include_str!("../examples/browser-search/pair.vts");

#[test]
fn record_parser_rejects_ambiguous_layouts_and_unsupported_effects() {
    for bad in [
        SOURCE.replace(
            "epoch: u64; active: boolean;",
            "epoch: u64; epoch: boolean;",
        ),
        SOURCE.replace("active: false };", "unknown: false };"),
        SOURCE.replace("state.epoch, active: false", "state.missing, active: false"),
        SOURCE.replace("state.epoch, active: false", "state__epoch, active: false"),
        SOURCE.replace(
            "state.epoch, active: false",
            "state.epoch, active: state.active()",
        ),
        SOURCE.replace(
            "epoch: u64; active: boolean;",
            "epoch: SearchState; active: boolean;",
        ),
        SOURCE.replace(
            "return { epoch: state.epoch, active: false };",
            "return state;",
        ),
    ] {
        assert!(web::compile(&bad).is_err(), "accepted {bad}");
    }
    assert!(web::compile(&SOURCE.replace("type SearchState", "type\tSearchState")).is_ok());
}

#[test]
fn record_baselines_protect_relations_and_public_shapes_not_implementation_bodies() {
    let original = web::compile(SOURCE).unwrap();
    let refactor = web::compile(&SOURCE.replace(
        "return { epoch: state.epoch, active: false };",
        "return { active: false, epoch: state.epoch + 0n };",
    ))
    .unwrap();
    assert_eq!(original.protected, refactor.protected);
    for bad in [
        SOURCE.replace("ensures(result.active === false);", "ensures(true);"),
        SOURCE.replace("SearchDecision", "DifferentDecision"),
        SOURCE.replace("accepted", "approved"),
        SOURCE.replace("state: SearchState", "state: SearchDecision"),
    ] {
        assert_ne!(original.protected, web::compile(&bad).unwrap().protected);
    }
}

#[test]
#[ignore = "requires Z3 and Node; run with --include-ignored"]
fn record_transitions_prove_reject_mutants_and_drive_the_actual_adapter() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("transitions.vts");
    let protected = dir.path().join("baseline.json");
    let output = dir.path().join("policy.mjs");
    let compiled = web::compile(SOURCE).unwrap();
    fs::write(
        &protected,
        serde_json::to_string_pretty(&compiled.protected).unwrap(),
    )
    .unwrap();
    let build = || {
        Command::new(env!("CARGO_BIN_EXE_gilt-web"))
            .arg("build")
            .arg(&source)
            .arg(&protected)
            .arg(&output)
            .output()
            .unwrap()
    };
    for (from, to) in [
        ("active: false };", "active: state.active };"),
        (
            "accepted: state.active && ticket === state.epoch",
            "accepted: state.active",
        ),
        (
            "active: state.active && ticket !== state.epoch",
            "active: false",
        ),
        (
            "epoch: state.epoch < 18446744073709551615n ? state.epoch + 1n : state.epoch",
            "epoch: state.epoch < 18446744073709551615n ? state.epoch + 1n : 0n",
        ),
    ] {
        let mutated = SOURCE.replace(from, to);
        assert_ne!(mutated, SOURCE);
        let candidate = web::compile(&mutated).unwrap();
        assert_eq!(
            candidate.protected, compiled.protected,
            "body mutation must reach proof gate"
        );
        fs::write(&source, mutated).unwrap();
        let r = build();
        assert!(!r.status.success());
        assert!(!output.exists());
        let report: serde_json::Value = serde_json::from_slice(&r.stdout).unwrap();
        assert_eq!(report["status"], "failed");
        assert!(
            report["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["counterexample"].is_object()),
            "mutation needs a real counterexample: {report}"
        );
    }
    fs::write(
        &source,
        SOURCE.replace("ensures(result.active === false);", "ensures(true);"),
    )
    .unwrap();
    assert!(!build().status.success());
    assert!(!output.exists());
    fs::write(&source, SOURCE).unwrap();
    let r = build();
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    let original = fs::read(&output).unwrap();
    assert!(!build().status.success());
    assert_eq!(fs::read(&output).unwrap(), original);
    for name in ["controller.mjs", "check.mjs"] {
        fs::copy(
            format!("examples/browser-search/{name}"),
            dir.path().join(name),
        )
        .unwrap();
    }
    let node = Command::new("node")
        .arg(dir.path().join("check.mjs"))
        .output()
        .unwrap();
    assert!(
        node.status.success(),
        "{}",
        String::from_utf8_lossy(&node.stderr)
    );
}

#[test]
#[ignore = "requires Z3 and Node; run with --include-ignored"]
fn only_the_current_search_can_publish_decoded_results() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let policy = Command::new(env!("CARGO_BIN_EXE_gilt-web"))
        .args([
            "build",
            "examples/browser-search/transitions.vts",
            "examples/browser-search/transitions.contracts.json",
        ])
        .arg(dir.join("policy.mjs"))
        .output()
        .unwrap();
    assert!(policy.status.success(), "{policy:?}");
    let bindings = browser::build("tests/search-response.gilt".as_ref(), &dir.join("app"))
        .output()
        .unwrap();
    assert!(bindings.status.success(), "{bindings:?}");
    fs::copy(
        "examples/browser-search/lifecycle.mjs",
        dir.join("lifecycle.mjs"),
    )
    .unwrap();
    let check = browser::node(dir)
        .arg(include_str!("search-lifecycle.mjs"))
        .output()
        .unwrap();
    assert!(
        check.status.success(),
        "{}",
        String::from_utf8_lossy(&check.stderr)
    );
}

#[test]
#[ignore = "requires Z3, Node and GCC; run with --include-ignored"]
fn pair_policy_replays_duplicate_admission_and_checks_both_orders() {
    let dir = tempfile::tempdir().unwrap();
    let example = std::path::Path::new("examples/browser-search");
    let build = |source: &std::path::Path, policy: &str, output: &str| {
        Command::new(env!("CARGO_BIN_EXE_gilt-web"))
            .arg("build")
            .arg(source)
            .arg(example.join(format!("{policy}.contracts.json")))
            .arg(dir.path().join(output))
            .output()
            .unwrap()
    };
    let bad = dir.path().join("duplicate.vts");
    fs::write(&bad, PAIR.replace(" && state.first !== source;", ";")).unwrap();
    let rejected = build(&bad, "pair", "pair.mjs");
    assert!(!rejected.status.success());
    assert!(!dir.path().join("pair.mjs").exists());
    let report: serde_json::Value = serde_json::from_slice(&rejected.stdout).unwrap();
    assert!(report["functions"].as_array().unwrap().iter().any(|f| {
        f["name"] == "g_finishSource__witness" && f["counterexample_replayed"] == true
    }));
    let input = &report["diagnostics"][0]["counterexample"];
    assert_eq!(input["state__active"], true);
    assert_eq!(input["ticket"], input["state__epoch"]);
    assert_eq!(input["source"], input["state__first"]);
    assert!(matches!(input["source"].as_u64(), Some(1 | 2)));

    for (policy, output) in [("transitions", "policy.mjs"), ("pair", "pair.mjs")] {
        let run = build(&example.join(format!("{policy}.vts")), policy, output);
        assert!(run.status.success(), "{run:?}");
    }
    let check = dir.path().join("check-pair.mjs");
    fs::copy(example.join("check-pair.mjs"), &check).unwrap();
    let node = Command::new("node").arg(check).output().unwrap();
    assert!(node.status.success(), "{node:?}");

    let out = dir.path().join("tasks");
    let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .arg("runtime")
        .arg(example.join("scripted.gilt"))
        .arg("--out")
        .arg(&out)
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    for file in ["pair-controller.mjs", "check-scripted.mjs"] {
        fs::copy(example.join(file), dir.path().join(file)).unwrap();
    }
    let scripted = Command::new("node")
        .arg(dir.path().join("check-scripted.mjs"))
        .arg(out.join("program"))
        .output()
        .unwrap();
    assert!(scripted.status.success(), "{scripted:?}");

    check_channel_schedules(dir.path(), example);
}

#[test]
#[ignore = "requires Node, GCC, GNU ld wrappers and libcurl; run with --include-ignored"]
fn pair_native_search_publishes_only_current_successful_results() {
    let dir = tempfile::tempdir().unwrap();
    let example = std::path::Path::new("examples/browser-search");
    let native =
        gilt::runtime::emit(include_str!("../examples/browser-search/native.gilt")).unwrap();
    fs::write(
        dir.path().join("native.c"),
        format!("{native}\n{}", include_str!("fixtures/search_cleanup.c")),
    )
    .unwrap();
    let driver = dir.path().join("check-native.mjs");
    fs::copy(example.join("check-native.mjs"), &driver).unwrap();
    for workers in [1, 2] {
        let compiled = Command::new("gcc")
            .current_dir(dir.path())
            .arg(format!("-DGILT_TASK_WORKERS={workers}"))
            .args([
                "native.c",
                "-DGILT_TASK_LIMIT=2",
                "-DGILT_TASK_QUEUE=2",
                "-DGILT_TASK_BYTES=2",
                "-DGILT_IO_HANDLES=2",
                "-DGILT_IO_TRANSFERS=2",
                "-DGILT_IO_ALLOCATIONS=2",
                "-DGILT_IO_PENDING_BYTES=1026",
                "-Wl,--wrap=curl_easy_cleanup,--wrap=free,--wrap=pthread_create",
                "-pthread",
                "-lcurl",
                "-o",
                "native",
            ])
            .output()
            .unwrap();
        assert!(compiled.status.success(), "{compiled:?}");
        let native = Command::new("node")
            .arg(&driver)
            .arg(dir.path().join("native"))
            .arg(workers.to_string())
            .output()
            .unwrap();
        assert!(native.status.success(), "{native:?}");
    }
}

fn check_channel_schedules(path: &std::path::Path, example: &std::path::Path) {
    let first = "send first(replies,move(a));";
    let second = "send second(replies,move(b));";
    let receive = "let one = join(sourceA); let aStatus = receive(replies,out); assert(aStatus == 1); print(out[0]);";
    let last = "let two = join(sourceB); let bStatus = receive(replies,out); assert(bStatus == 1); print(out[0]);";
    for (name, actions) in [
        ("early", [first, receive, second, last]),
        ("late", [first, second, receive, last]),
    ] {
        for cut in 0..=4 {
            let mut steps = actions[..cut].join("\n");
            if !steps.contains("join(sourceA)") {
                steps += "cancel(sourceA);";
            }
            if !steps.contains("join(sourceB)") {
                steps += "cancel(sourceB);";
            }
            if steps.contains(second) && !steps.contains("join(sourceA)") {
                steps += "cancel(second);";
            }
            let source = format!(
                "program {{
                budget(2);
                buffer a[1,1] {{ buffer b[1,1] {{ buffer out[0,0] {{
                    a[0] = arg(1);
                    b[0] = arg(2);
                    scope {{
                        channel replies[1];
                        spawn sourceA(ok=arg(3)) {{ assert(ok); return ok; }}
                        spawn sourceB(ok=arg(4)) {{ assert(ok); return ok; }}
                        {steps}
                    }}
                }} else {{ assert(0); }} }} else {{ assert(0); }} }} else {{ assert(0); }}
            }}"
            );
            let c = path.join("channel.c");
            fs::write(&c, gilt::runtime::emit(&source).unwrap()).unwrap();
            assert!(
                Command::new("gcc")
                    .arg("-DGILT_TASK_TRACE=32")
                    .arg(c)
                    .arg("-o")
                    .arg(path.join(format!("{name}{cut}")))
                    .status()
                    .unwrap()
                    .success()
            );
        }
    }
    for file in ["schedules.mjs", "check-schedules.mjs"] {
        fs::copy(example.join(file), path.join(file)).unwrap();
    }
    let schedules = Command::new("node")
        .current_dir(path)
        .arg("check-schedules.mjs")
        .output()
        .unwrap();
    assert!(schedules.status.success(), "{schedules:?}");
}

#[test]
#[ignore = "requires Z3; run with --include-ignored"]
fn composed_transition_properties_are_proved_over_full_width_inputs() {
    let c = web::compile(SOURCE).unwrap();
    let pair = web::compile(PAIR).unwrap();
    let properties = r#"
fn stale_after_start(epoch: u64, active: bool, ticket: u64) -> bool
 requires epoch < 18446744073709551615;
 requires ticket <= epoch;
 ensures result == false;
 { g_finishSearch__accepted(g_startSearch__epoch(epoch, active), g_startSearch__active(epoch, active), ticket) }
fn no_finish_after_cancel(epoch: u64, active: bool, ticket: u64) -> bool
 ensures result == false;
 { g_finishSearch__accepted(g_cancelSearch__epoch(epoch, active), g_cancelSearch__active(epoch, active), ticket) }
fn no_duplicate_finish(epoch: u64, ticket: u64) -> bool
 ensures result == false;
 { g_finishSearch__accepted(epoch, g_finishSearch__active(epoch, true, ticket), ticket) }
fn fresh_after_start(epoch: u64, active: bool) -> bool
 requires epoch < 18446744073709551615;
 ensures result;
 { g_finishSearch__accepted(g_startSearch__epoch(epoch, active), g_startSearch__active(epoch, active), g_startSearch__epoch(epoch, active)) }
fn pair_admission(epoch: u64, active: bool, first: u64, ticket: u64, source: u64, success: bool) -> bool
 ensures result == (g_finishSearch__accepted(epoch, active, ticket) && first <= 2 && (source == 1 || source == 2) && source != first);
 { g_finishSource__accepted(epoch, active, first, ticket, source, success) }
fn second_completion(epoch: u64, first: u64, ticket: u64, source: u64, success: bool) -> bool
 requires first == 1 || first == 2;
 ensures result == (ticket == epoch && success && ((first == 1 && source == 2) || (first == 2 && source == 1)));
 { g_finishSource__publish(
     g_finishSource__epoch(epoch, true, 0, epoch, first, true),
     g_finishSource__active(epoch, true, 0, epoch, first, true),
     g_finishSource__first(epoch, true, 0, epoch, first, true),
     ticket, source, success) }
fn closed_after_pair(epoch: u64, first: u64, second: u64, ticket: u64, source: u64, success: bool) -> bool
 requires (first == 1 && second == 2) || (first == 2 && second == 1);
 ensures result == false;
 { g_finishSource__accepted(epoch, g_finishSource__active(epoch, true, first, epoch, second, true), first, ticket, source, success) }
"#;
    let run = symbolic::prove(
        &(c.lowered + &pair.lowered + properties),
        None,
        &symbolic::solver_path(),
    );
    assert_eq!(
        run.report.status,
        "passed",
        "{}",
        serde_json::to_string_pretty(&run.report).unwrap()
    );
}
