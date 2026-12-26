use gilt::{symbolic, web};
use std::{fs, process::Command};

const SOURCE: &str = include_str!("../examples/browser-search/transitions.vts");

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
#[ignore = "requires Z3; run with --include-ignored"]
fn composed_transition_properties_are_proved_over_full_width_inputs() {
    let c = web::compile(SOURCE).unwrap();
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
"#;
    let run = symbolic::prove(&(c.lowered + properties), None, &symbolic::solver_path());
    assert_eq!(
        run.report.status,
        "passed",
        "{}",
        serde_json::to_string_pretty(&run.report).unwrap()
    );
}
