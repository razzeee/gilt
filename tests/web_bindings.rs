use gilt::{symbolic, web};

const SOURCE: &str = "type State = { epoch: u64; active: boolean; };\nexport function f(state: State): State { ensures(result.epoch === state.epoch && result.active === state.active); return {epoch: state.epoch, active: state.active}; }";

fn with_body(body: &str) -> String {
    SOURCE.replace("return {epoch: state.epoch, active: state.active};", body)
}

#[test]
fn local_bindings_do_not_change_protected_interfaces_and_cannot_escape_scope() {
    let original = web::compile(SOURCE).unwrap();
    let bound = web::compile(&with_body(
        "const epoch = state.epoch; const active: boolean = state.active; return {epoch, active};",
    ))
    .unwrap();
    assert_eq!(original.protected, bound.protected);
    assert_ne!(
        original.verification_contracts,
        bound.verification_contracts
    );
    for bad in [
        "const state = 0n; return {epoch: state, active: false};",
        "const x = later; const later = state.epoch; return {epoch: x, active: state.active};",
        "const x = x; return {epoch: x, active: state.active};",
        "const x = state.epoch; const x = 0n; return {epoch: x, active: state.active};",
        "let epoch = state.epoch; return {epoch, active: state.active};",
        "const epoch = state.epoch; epoch = 0n; return {epoch, active: state.active};",
        "const epoch: boolean = state.epoch; return {epoch, active: state.active};",
        "const alias = state; return {epoch: alias.epoch, active: alias.active};",
    ] {
        assert!(web::compile(&with_body(bad)).is_err(), "accepted {bad}");
    }
}

#[test]
#[ignore = "requires Z3; run with --include-ignored"]
fn every_initializer_is_checked_eagerly_even_when_unused_or_later_guarded() {
    for body in [
        "const unused = state.epoch + 1n; return {epoch: state.epoch, active: state.active};",
        "const next = state.epoch + 1n; const safe = state.epoch < 18446744073709551615n; return {epoch: safe ? next - 1n : state.epoch, active: state.active};",
    ] {
        let compiled = web::compile(&with_body(body)).unwrap();
        assert_eq!(compiled.protected, web::compile(SOURCE).unwrap().protected);
        let result = symbolic::prove(&compiled.lowered, None, &symbolic::solver_path());
        assert_eq!(result.report.status, "failed");
        assert!(
            result
                .report
                .diagnostics
                .iter()
                .any(|d| d.counterexample.is_some())
        );
    }
    let safe = web::compile(&with_body("const room = state.epoch < 18446744073709551615n; const next = room ? state.epoch + 1n : state.epoch; return {epoch: room ? next - 1n : next, active: state.active};")).unwrap();
    let result = symbolic::prove(&safe.lowered, None, &symbolic::solver_path());
    assert_eq!(
        result.report.status,
        "passed",
        "{}",
        serde_json::to_string_pretty(&result.report).unwrap()
    );
}

#[test]
#[ignore = "requires Z3 and Node; run with --include-ignored"]
fn bound_body_edits_pass_cli_gate_without_rebaselining_and_keep_runtime_domains() {
    use std::{fs, process::Command};
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.vts");
    let baseline = dir.path().join("baseline.json");
    let output = dir.path().join("policy.mjs");
    fs::write(
        &baseline,
        serde_json::to_string(&web::compile(SOURCE).unwrap().protected).unwrap(),
    )
    .unwrap();
    let build = || {
        Command::new(env!("CARGO_BIN_EXE_gilt-web"))
            .arg("build")
            .arg(&source)
            .arg(&baseline)
            .arg(&output)
            .output()
            .unwrap()
    };
    fs::write(
        &source,
        with_body(
            "const unused = state.epoch + 1n; return {epoch: state.epoch, active: state.active};",
        ),
    )
    .unwrap();
    assert!(!build().status.success());
    assert!(!output.exists());
    fs::write(
        &source,
        with_body(
            "const epoch = state.epoch; const active = state.active; return {epoch, active};",
        ),
    )
    .unwrap();
    let result = build();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    fs::write(dir.path().join("check.mjs"),"import assert from 'node:assert/strict'; import {f} from './policy.mjs'; let reads=0; const out=f({get epoch(){reads++;return 18446744073709551615n;},active:true}); assert.equal(reads,1); assert.deepEqual(out,{epoch:18446744073709551615n,active:true}); assert(Object.isFrozen(out)); assert.throws(()=>f({epoch:1,active:true}),TypeError);").unwrap();
    assert!(
        Command::new("node")
            .arg(dir.path().join("check.mjs"))
            .status()
            .unwrap()
            .success()
    );
}
