use gilt::{engine, symbolic, syntax};
use std::{fs, process::Command};

const SOURCE: &str = include_str!("fixtures/tagged.gilt");
const UNIONS: &str = include_str!("../examples/unions.gilt");
const FINITE: &str = "
fn unwrap(x:Option<u8>)->u8
    ensures match x { None => result == 0, Some(n) => result == n };
{ match (x) { Some(y) => y, None => 0, } }
fn identity(x:Result<u8,u8>)->Result<u8,u8>
    ensures match result { Ok(n) => match x { Ok(y) => y == n, Err(e) => false }, Err(e) => match x { Ok(y) => false, Err(z) => z == e } };
{ match x { Err(b) => Err(b), Ok(a) => Ok(a) } }
test empty { unwrap(None) == unwrap(Some(0)) }
test distinct { match identity(Err(1)) { Ok(v) => false, Err(v) => v == 1 } }";

#[test]
fn unions_enumerate_by_case_and_preserve_identifiers() {
    let report = gilt::check(FINITE, true);
    assert_eq!(report.status, "passed", "{:?}", report.diagnostics);
    assert_eq!(report.functions[0].admitted_inputs, 257);
    assert_eq!(report.functions[1].admitted_inputs, 512);
    assert_eq!(report.tests_passed, 2);
    let formatted = syntax::format(FINITE).unwrap();
    assert_eq!(formatted, syntax::format(&formatted).unwrap());
    assert_eq!(gilt::check(&formatted, true).status, "passed");
    let large = gilt::check(
        "fn f(a:Option<u8>,b:Option<u8>)->bool requires false; {true}",
        false,
    );
    assert_eq!(large.functions[0].total_inputs, 257 * 257);
    assert_eq!(large.diagnostics[0].code, "verification-limit");
    let old = "fn match(None:bool)->bool {None} fn Some(Ok:u8)->u8 {Ok}
        fn Result(match:u8)->u8 { if match(true) { Some(match) } else {0} }";
    assert_eq!(gilt::check(old, false).status, "passed");
    let named = "fn match(x:u8)->Option<u8>{Some(x)}
        test t { match (match(1)) {None=>false, Some(n)=>n==1} }";
    let formatted = syntax::format(named).unwrap();
    assert_eq!(gilt::check(&formatted, true).status, "passed");
    assert_eq!(syntax::format(&formatted).unwrap(), formatted);
}

#[test]
fn mixed_result_enumerates_ascending_payloads_in_case_order() {
    let values = (-128..=127)
        .map(|n| ("Ok", n))
        .chain((0..=255).map(|n| ("Err", n)));
    for (index, (case, payload)) in values.enumerate() {
        let source = format!(
            "fn read(x:Result<i8,u8>)->bool ensures result;
             {{ match x {{ {case}(n) => n != {payload}, {}(n) => true }} }}",
            if case == "Ok" { "Err" } else { "Ok" }
        );
        let report = gilt::check(&source, false);
        assert_eq!(report.functions[0].total_inputs, 512);
        assert_eq!(report.functions[0].admitted_inputs, index + 1);
        let error = &report.diagnostics[0];
        assert_eq!(error.code, "postcondition");
        assert_eq!(
            serde_json::to_value(&error.counterexample).unwrap()["x"],
            serde_json::json!({"case":case,"payload":payload})
        );
    }
}

#[test]
fn match_checks_the_selected_integer_payload_before_binding() {
    use engine::Value::{Bool, Number, Tagged};
    use syntax::Case::{Err, Ok, Some as Present};

    let source = "fn read(x:Result<i16,u16>)->bool {
        match x { Err(n) => n == 65535, Ok(n) => n == -32768 }
    }";
    let mut program = syntax::parse(source).unwrap();
    engine::typecheck(&mut program).unwrap();
    let read = |case, value: Option<engine::Value>| {
        let mut env = engine::Env::from([("x".into(), Tagged(case, value.map(Box::new)))]);
        engine::execute(&program.functions[0], &mut env, &program)
    };
    assert_eq!(read(Ok, Some(Number((-32768).into()))).unwrap(), Bool(true));
    assert_eq!(read(Err, Some(Number(65535.into()))).unwrap(), Bool(true));
    for (case, payload, code) in [
        (Ok, Some(Number(32768.into())), "argument-range"),
        (Err, Some(Number((-1).into())), "argument-range"),
        (Present, Some(Number(1.into())), "type"),
        (Ok, None, "type"),
        (Err, Some(Bool(false)), "type"),
    ] {
        let error = read(case, payload).unwrap_err();
        assert_eq!(error.code, code);
        assert_eq!(&source[error.start..error.end], "x");
    }
}

#[test]
fn wide_constructors_use_the_selected_cases_range() {
    for (bits, low, high) in [
        (16, "-32768", "65535"),
        (32, "-2147483648", "4294967295"),
        (64, "-9223372036854775808", "18446744073709551615"),
    ] {
        let source = format!(
            "fn read(ok:bool)->Result<i{bits},u{bits}> {{
                if ok {{ Ok({low}) }} else {{ Err({high}) }}
            }}
            fn signed(x:Result<i{bits},u{bits}>)->Option<i{bits}> {{
                match x {{ Err(n) => None, Ok(n) => Some(n) }}
            }}
            test negative {{ match signed(read(true)) {{ None => false, Some(n) => n == {low} }} }}
            test positive {{ match read(false) {{ Ok(n) => false, Err(n) => n == {high} }} }}"
        );
        let report = gilt::examples(&source);
        assert_eq!(report.tests_passed, 2, "{report:?}");
        for (case, valid, invalid) in [("Ok", low, high), ("Err", high, low)] {
            let bad = source.replace(&format!("{case}({valid})"), &format!("{case}({invalid})"));
            let report = gilt::examples(&bad);
            let error = &report.diagnostics[0];
            assert_eq!(error.code, "type");
            assert_eq!(&bad[error.start..error.end], invalid);
        }
    }
}

#[test]
fn wide_union_limits_include_every_case_before_filtering() {
    for (ty, count) in [("Option<u16>", 65537), ("Result<i16,u16>", 131072)] {
        let source = format!("fn read(x:{ty})->bool requires false; {{true}}");
        let report = gilt::check(&source, false);
        assert_eq!(report.diagnostics[0].code, "verification-limit");
        assert_eq!(report.functions[0].status, "inconclusive");
        assert_eq!(report.functions[0].total_inputs, count);
        assert_eq!(report.functions[0].admitted_inputs, 0);
    }
}

#[test]
#[ignore = "requires Z3"]
fn mixed_result_review_protects_payload_order_and_replays_each_case() {
    let source = "fn read(x:Result<i64,u64>)->Result<i64,u64>
        ensures match x {
            Ok(n) => match result { Ok(v) => v == n, Err(v) => false },
            Err(n) => match result { Ok(v) => false, Err(v) => v == n }
        };
        { match x { Err(b) => Err(b), Ok(a) => Ok(a) } }";
    let review =
        serde_json::to_string(&gilt::baseline::snapshot(&syntax::parse(source).unwrap())).unwrap();
    let solver = symbolic::solver_path();
    let prove = |candidate: &str| symbolic::prove(candidate, Some(&review), &solver).report;
    let report = prove(source);
    assert_eq!(report.status, "passed", "{report:?}");
    let flip = source.replace(
        "Err(b) => Err(b), Ok(a) => Ok(a)",
        "Err(b) => Ok(b), Ok(a) => Err(a)",
    );
    for swapped in [
        source.replace("i64,u64", "u64,i64"),
        flip.replace("x:Result<i64,u64>", "x:Result<u64,i64>"),
        flip.replace("->Result<i64,u64>", "->Result<u64,i64>"),
    ] {
        let report = prove(&swapped);
        assert_eq!(report.diagnostics[0].code, "contract-changed", "{report:?}");
    }
    let contract = &source[source.find("match x").unwrap()..source.find(';').unwrap()];
    for (original, faulty, case, payload) in [
        (
            "Ok(a)",
            "if a == 0 { Err(0) } else { Ok(a) }",
            "Ok",
            serde_json::json!(0),
        ),
        (
            "Ok(a)",
            "if a == -9223372036854775808 { Ok(0) } else { Ok(a) }",
            "Ok",
            serde_json::json!(i64::MIN),
        ),
        (
            "Ok(a)",
            "if a == 9223372036854775807 { Ok(0) } else { Ok(a) }",
            "Ok",
            serde_json::json!(i64::MAX),
        ),
        (
            "Err(b)",
            "if b == 0 { Ok(0) } else { Err(b) }",
            "Err",
            serde_json::json!(0),
        ),
        (
            "Err(b)",
            "if b == 18446744073709551615 { Err(0) } else { Err(b) }",
            "Err",
            serde_json::json!(u64::MAX),
        ),
    ] {
        let candidate = source.replace(&format!("=> {original}"), &format!("=> {faulty}"));
        let report = prove(&candidate);
        assert!(report.functions[0].counterexample_replayed, "{report:?}");
        let error = &report.diagnostics[0];
        assert_eq!(
            serde_json::to_value(&error.counterexample).unwrap()["x"],
            serde_json::json!({"case":case,"payload":payload})
        );
        assert_eq!(error.code, "postcondition");
        assert_eq!(&candidate[error.start..error.end], contract);
    }
}

#[test]
fn reject_incomplete_matches_and_ill_typed_dead_code() {
    for bad in [
        "fn f(x:Option<u8>)->u8 { match x { None => 1 } }",
        "fn f(x:Option<u8>)->u8 { match x { None => 0, None => 1 } }",
        "fn f(x:Option<u8>)->u8 { match x { Ok(n) => n, Err(e) => e } }",
        "fn f(x:Option<u8>)->u8 { match x { Some(n) => n, None => n } }",
        "fn f(x:Option<u8>)->u8 { match x { Some(x) => x, None => 0 } }",
        "fn f(x:Option<u8>)->u8 { match x { Some(y) => true, None => 0 } }",
        "fn f(x:Option<u8>)->bool { x == x }",
        "fn f(x:Option<u8>)->u8 { x + 1 }",
        "fn f()->Option<u8> { if true { None } else { Some(256) } }",
        "fn f()->Option<Option<u8>> { Some(Some(false)) }",
        "fn f()->Result<u8,bool> { Err(1) }",
        "fn f()->bool { match Some(1) { Some(x) => true, None => false } }",
        "fn f(x:Option<u8>)->u8 { match x {None => 0, Some(a) => f(Some(a))} }",
    ] {
        assert_eq!(gilt::examples(bad).status, "failed", "{bad}");
    }
}

#[test]
#[ignore = "requires Z3 and GCC"]
fn tagged_proofs_protect_types_and_replay_the_active_case() {
    let solver = symbolic::solver_path();
    let lazy = "fn choose(x:bool)->Option<u8>
        ensures match result {None=>!x,Some(n)=>x && n==1};
        {if x {Some(1)} else {None}}
        fn divide(x:bool)->u8 ensures result==1;
        {match choose(x) {None=>1,Some(n)=>1/n}}";
    assert_eq!(gilt::check(lazy, false).status, "passed");
    let mut modular = symbolic::Verifier::modular(&solver);
    assert_eq!(modular.prove(lazy, None).report.status, "passed");
    let bad = lazy.replace("1/n", "1/(n-1)");
    assert_eq!(
        modular.prove(&bad, None).report.diagnostics[0].code,
        "arithmetic"
    );
    assert_eq!(
        symbolic::Verifier::modular(&solver)
            .prove(FINITE, None)
            .report
            .status,
        "passed"
    );
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        gilt::native::validate(FINITE, &dir.path().join("native"), None)
            .unwrap()
            .admitted_cases,
        769
    );
    let trusted =
        serde_json::to_string(&gilt::baseline::snapshot(&syntax::parse(UNIONS).unwrap())).unwrap();
    let bad = symbolic::prove(&UNIONS.replace("Err(1)", "Ok(1)"), Some(&trusted), &solver);
    assert_eq!(
        bad.report.diagnostics[0].counterexample.as_ref().unwrap()["d"],
        engine::Value::Number(0.into())
    );
    assert!(bad.report.functions[1].counterexample_replayed);
    let changed = symbolic::prove(
        &UNIONS.replace("Result<u8, u8>", "Result<u8, u64>"),
        Some(&trusted),
        &solver,
    );
    assert_eq!(changed.report.diagnostics[0].code, "contract-changed");
    let broken =
        "fn f(x:Result<u64,bool>)->bool ensures result; {match x {Ok(n)=>true, Err(b)=>!b}}";
    let run = symbolic::prove(broken, None, &solver);
    assert!(run.report.functions[0].counterexample_replayed);
    assert_eq!(
        serde_json::to_value(&run.report.diagnostics[0]).unwrap()["counterexample"]["x"],
        serde_json::json!({"case":"Err","payload":true})
    );
    let spec = "fn accept(x:Option<u8>)->bool {true}
        fn g()->bool ensures accept(Some(256 - 1)); {true}";
    assert_eq!(symbolic::prove(spec, None, &solver).report.status, "passed");
    let bad = spec.replace("256 - 1", "256");
    assert_eq!(
        gilt::check(&bad, false).diagnostics[0].code,
        "argument-range"
    );
    assert_eq!(
        symbolic::prove(&bad, None, &solver).report.diagnostics[0].code,
        "argument-range"
    );
}

#[test]
#[ignore = "requires Z3, GCC and Node"]
fn union_abis_match_checked_arithmetic_and_reject_invalid_inputs() {
    let source = format!("{UNIONS}
        fn convert(x:Result<u64,bool>, fallback:u64)->Option<u64>
            ensures match result {{ None => match x {{Ok(n)=>false, Err(b)=>!b}}, Some(v) => match x {{Ok(n)=>n==v, Err(b)=>b && v==fallback}} }};
        {{ match x {{Ok(n)=>Some(n), Err(b)=>if b {{Some(fallback)}} else {{None}}}} }}
        fn guarded(x:Option<u8>)->u8 {{match x {{None=>0,Some(n)=>if n==0 {{0}} else {{255/n}}}}}}
        fn nested(x:bool)->bool {{match convert(Err(x), 9) {{None=>false,Some(n)=>n==9}}}}
        fn flags(x:Option<bool>)->Result<bool,u64> {{match x {{None=>Err(18446744073709551615), Some(b)=>Ok(!b)}}}}");
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    fs::write(d.join("policy.gilt"), &source).unwrap();
    let trusted = gilt::baseline::snapshot(&syntax::parse(&source).unwrap());
    fs::write(
        d.join("trusted.json"),
        serde_json::to_vec(&trusted).unwrap(),
    )
    .unwrap();
    for flags in [
        &["--target", "native", "--target", "web", "--out", "dual"][..],
        &["--target", "wasm", "--out", "wasm"],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(d)
            .args(["build", "policy.gilt", "--baseline", "trusted.json"])
            .args(flags)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{} {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let mut inputs = String::new();
    let mut expected = String::new();
    for x in 0..=u8::MAX {
        inputs.push_str(&format!("0 {x}\n"));
        let next = x.checked_add(1);
        expected.push_str(&format!(
            "{} {}\n",
            u8::from(next.is_some()),
            next.unwrap_or(0)
        ));
        for d in 0..=u8::MAX {
            inputs.push_str(&format!("1 {x} {d}\n"));
            let q = x.checked_div(d);
            expected.push_str(&format!("{} {}\n", u8::from(q.is_none()), q.unwrap_or(1)));
        }
    }
    inputs.push_str(
        "2 0 18446744073709551615 0\n2 1 1 42\n2 1 0 42\n3 0 0\n3 1 0\n3 1 5\n4 1\n5 0 0\n5 1 0\n",
    );
    expected
        .push_str("1 18446744073709551615\n1 42\n0 0\n0\n0\n51\n1\n1 18446744073709551615\n0 1\n");
    let run = |data: &str| {
        fs::write(d.join("input"), data).unwrap();
        Command::new(d.join("dual/program"))
            .stdin(fs::File::open(d.join("input")).unwrap())
            .output()
            .unwrap()
    };
    let native = run(&inputs);
    assert!(native.status.success());
    assert_eq!(native.stdout, expected.as_bytes());
    for data in ["3 2 0", "3 0 1", "3 1 256", "2 1 2 0", "5 1 2"] {
        assert_eq!(run(data).status.code(), Some(4));
    }
    fs::write(d.join("expected"), expected).unwrap();
    fs::write(d.join("check.mjs"),r#"
import * as js from './dual/program.mjs';
import {readFileSync} from 'node:fs';
import assert from 'node:assert/strict';
const w = new WebAssembly.Instance(new WebAssembly.Module(readFileSync('wasm/program.wasm'))).exports;
const answers = readFileSync('expected','utf8').trim().split('\n');
let i=0;
for(let x=0;x<256;x++){
    for(let d=-1;d<256;d++){
        const [tag,v]=answers[i++].split(' ').map(Number);
        const name=d<0?'successor':'quotient';
        const args=d<0?[x]:[x,d];
        assert.deepEqual(js[name](...args.map(BigInt)),[tag,BigInt(v)]);
        assert.deepEqual(w[name](...args),[tag,v]);
    }
}
assert.deepEqual(w.convert(0,-1n,0n),[1,-1n]);
assert.deepEqual(js.convert([0,2n**64n-1n],0n),[1,2n**64n-1n]);
for(const b of [false,true]){
    assert.deepEqual(w.convert(1,BigInt(b),42n),[Number(b),b?42n:0n]);
    assert.deepEqual(js.convert([1,b],42n),[Number(b),b?42n:0n]);
    assert.equal(w.nested(Number(b)),Number(b));
    assert.equal(js.nested(b),b);
    assert.deepEqual(w.flags(1,Number(b)),[0,BigInt(!b)]);
    assert.deepEqual(js.flags([1,b]),[0,!b]);
}
assert.deepEqual(w.flags(0,0),[1,-1n]);
assert.deepEqual(js.flags([0,0n]),[1,2n**64n-1n]);
assert.equal(w.guarded(0,0),0);
assert.equal(js.guarded([0,0n]),0n);
for(const args of [[2,0],[0,1],[1,256],[1,-1]]){
    assert.throws(()=>w.guarded(...args),WebAssembly.RuntimeError);
    assert.throws(()=>js.guarded([args[0],BigInt(args[1])]),TypeError);
}
assert.throws(()=>w.convert(1,2n**32n,0n),WebAssembly.RuntimeError);
for(const x of [[0,-1n],[0,2n**64n],[1,1n],[1],null,[0,0n,0n]])assert.throws(()=>js.convert(x,0n),TypeError);
"#).unwrap();
    assert!(
        Command::new("node")
            .current_dir(d)
            .arg("check.mjs")
            .status()
            .unwrap()
            .success()
    );
}

#[test]
#[ignore = "requires Z3, GCC and Node"]
fn tags_and_payloads_agree_with_checked_byte_operations() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let mut program = syntax::parse(SOURCE).unwrap();
    engine::validate(&mut program).unwrap();
    let trusted = serde_json::to_string(&gilt::baseline::snapshot(&program)).unwrap();
    let mutant = SOURCE.replace("!(d > 0)", "false");
    let run = symbolic::prove(&mutant, Some(&trusted), &symbolic::solver_path());
    assert_eq!(run.report.status, "failed");
    assert!(run.report.diagnostics.iter().any(|e| {
        e.code == "postcondition"
            && e.counterexample
                .as_ref()
                .is_some_and(|env| env["d"] == engine::Value::Number(0.into()))
    }));
    fs::write(dir.join("policy.gilt"), SOURCE).unwrap();
    fs::write(dir.join("trusted.json"), trusted).unwrap();
    for flags in [
        &["--target", "native", "--target", "web", "--out", "dual"][..],
        &["--target", "wasm", "--out", "wasm"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args(["build", "policy.gilt", "--baseline", "trusted.json"])
            .args(flags)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
    }
    let mut inputs = String::new();
    let mut answers = Vec::new();
    for x in 0..=u8::MAX {
        let successor = x.checked_add(1);
        inputs.push_str(&format!("0 {x}\n1 {x}\n"));
        answers.extend([u8::from(successor.is_some()), successor.unwrap_or_default()]);
        for d in 0..=u8::MAX {
            let quotient = x.checked_div(d).ok_or(1);
            inputs.push_str(&format!("2 {x} {d}\n3 {x} {d}\n"));
            answers.extend([u8::from(quotient.is_err()), quotient.unwrap_or_else(|e| e)]);
        }
    }
    fs::write(dir.join("inputs"), inputs).unwrap();
    fs::write(dir.join("expected"), &answers).unwrap();
    let native = Command::new(dir.join("dual/program"))
        .stdin(fs::File::open(dir.join("inputs")).unwrap())
        .output()
        .unwrap();
    assert!(native.status.success());
    let actual = String::from_utf8(native.stdout).unwrap();
    assert!(
        actual
            .lines()
            .map(|line| line.parse::<u8>().unwrap())
            .eq(answers)
    );
    let script = r#"
import * as js from './dual/program.mjs';
import {readFileSync} from 'node:fs';
const wasm = new WebAssembly.Instance(new WebAssembly.Module(readFileSync('wasm/program.wasm'))).exports;
const expected = readFileSync('expected');
const names = ['successor_present', 'successor_payload', 'quotient_error', 'quotient_payload'];
let i = 0;
for (const row of readFileSync('inputs','utf8').trim().split('\n')) {
    const [index, ...args] = row.split(' ').map(Number);
    const name = names[index];
    if (Number(js[name](...args.map(BigInt))) !== expected[i] || wasm[name](...args) !== expected[i])
        throw Error(`${name}(${args}) expected ${expected[i]}`);
    i++;
}
if (i !== expected.length) throw Error('missing calls');
"#;
    fs::write(dir.join("compare.mjs"), script).unwrap();
    assert!(
        Command::new("node")
            .current_dir(dir)
            .arg("compare.mjs")
            .status()
            .unwrap()
            .success()
    );
}
