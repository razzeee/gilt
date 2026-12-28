use gilt::{baseline, web};
use std::{fs, process::Command};

const SOURCE: &str = include_str!("../examples/browser-search/policy.vts");

#[test]
fn web_dialect_rejects_implicit_numbers_dynamic_code_and_unsupported_arithmetic() {
    for source in [
        "export function f(x: u64): u64 { return x + 1; }",
        "export function f(x: number): number { return x; }",
        "export function f(x: u64): boolean { return x == 1n; }",
        "export function f(x: u64): u64 { return x / 2n; }",
        "export function f(x: u64): u64 { return eval(x); }",
        "export function f(x: u64): u64 { return x; console.log(x); }",
        "export function f(x: u64): u64 { return x.foo; }",
    ] {
        assert!(web::parse(source).is_err(), "accepted {source}");
    }
    let program = web::parse(SOURCE).unwrap();
    let canonical = web::lower(&program);
    assert!(gilt::syntax::parse(&canonical).is_ok());
    let protected = serde_json::to_string(&baseline::snapshot(&program)).unwrap();
    let weak =
        web::parse(&SOURCE.replace("result === (active && current === ticket)", "true")).unwrap();
    assert!(baseline::compare(&weak, &protected).is_err());
}

#[test]
#[ignore = "requires Z3 and Node; run with --include-ignored"]
fn web_proof_gate_runtime_boundaries_and_atomic_publication() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("policy.vts");
    let baseline = dir.path().join("contracts.json");
    let output = dir.path().join("policy.mjs");
    fs::write(&source, SOURCE).unwrap();
    let compiler = env!("CARGO_BIN_EXE_gilt-web");
    let snapshot = Command::new(compiler)
        .arg("baseline")
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        snapshot.status.success(),
        "{}",
        String::from_utf8_lossy(&snapshot.stderr)
    );
    fs::write(&baseline, snapshot.stdout).unwrap();
    let build = || {
        Command::new(compiler)
            .arg("build")
            .arg(&source)
            .arg(&baseline)
            .arg(&output)
            .output()
            .unwrap()
    };
    assert!(build().status.success());
    let original = fs::read(&output).unwrap();
    assert!(
        !build().status.success(),
        "must not overwrite existing output"
    );
    assert_eq!(fs::read(&output).unwrap(), original);
    fs::remove_file(&output).unwrap();
    for bad in [
        SOURCE.replace("return active && current === ticket;", "return active;"),
        SOURCE.replace("return epoch + 1n;", "return epoch;"),
        SOURCE.replace(
            "ensures(result === (active && current === ticket));",
            "ensures(true);",
        ),
    ] {
        fs::write(&source, bad).unwrap();
        assert!(!build().status.success());
        assert!(!output.exists());
    }
    fs::write(&source, SOURCE).unwrap();
    assert!(build().status.success());
    fs::write(dir.path().join("check.mjs"), "import assert from 'node:assert/strict'; import {nextEpoch,canPublish} from './policy.mjs'; assert.equal(nextEpoch(18446744073709551614n),18446744073709551615n); assert.throws(()=>nextEpoch(18446744073709551615n)); assert.throws(()=>nextEpoch(1)); assert.equal(canPublish(2n,1n,true),false);").unwrap();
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
#[ignore = "requires Node; run with --include-ignored"]
fn emitted_javascript_matches_all_u8_inputs_for_branching_and_calls() {
    let source = "export function bump(x: u8): u8 { return x === 255n ? x : x + 1n; }
        export function choose(x: u8, yes: boolean): u8 { return yes ? bump(x) : (x === 0n ? 0n : x - 1n); }";
    let p = web::parse(source).unwrap();
    assert_eq!(gilt::check(&web::lower(&p), true).status, "passed");
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("policy.mjs"), web::emit(&p).unwrap()).unwrap();
    fs::write(dir.path().join("check.mjs"), "import {choose} from './policy.mjs';\nfor(let x=0n;x<256n;x++) for(const yes of [false,true]) { const expected=yes?(x===255n?x:x+1n):(x===0n?0n:x-1n); if(choose(x,yes)!==expected) throw Error('mismatch'); }").unwrap();
    assert!(
        Command::new("node")
            .arg(dir.path().join("check.mjs"))
            .status()
            .unwrap()
            .success()
    );
}
