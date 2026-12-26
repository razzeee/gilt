use gilt::{engine, symbolic, syntax};
use std::{fs, process::Command};

const SOURCE: &str = include_str!("fixtures/tagged.gilt");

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
    for target in ["both", "wasm"] {
        let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args([
                "build",
                "policy.gilt",
                "--baseline",
                "trusted.json",
                "--target",
                target,
                "--out",
                target,
            ])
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
    let native = Command::new(dir.join("both/program"))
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
import * as js from './both/program.mjs';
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
