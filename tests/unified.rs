use gilt::{audit, check, engine, syntax, web};
use serde_json::Value;
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

#[test]
fn hints_distinguish_permitted_results_from_counterexamples() {
    let report = serde_json::to_value(audit::audit(
        "
        fn identity(x: u8) -> u8 ensures result >= x; { x }
        fn saturated(x: u8) -> u8 ensures result >= x; { if x == 255 { x } else { x + 1 } }
        fn exact(x: u8) -> u8 ensures result <= x; ensures result == x; { x }
        fn large(x: u64) -> u64 ensures result >= x; { x }
    ",
    ))
    .unwrap();
    assert_eq!(report["status"], "completed");
    assert_eq!(report["hints"].as_array().unwrap().len(), 1);
    assert_eq!(report["hints"][0]["function"], "identity");
    assert_eq!(report["hints"][0]["permitted_input"], 0);
    assert_eq!(report["hints"][0]["permitted_result"], 1);
    assert_eq!(report["skipped"][0], "large");
    assert_eq!(
        audit::audit("fn bad(x: u8) -> u8 ensures result >= x; { 0 }").status,
        "failed"
    );
}

#[test]
fn failure_traces_selected_arm_without_evaluating_the_other() {
    let source = "fn f(x: u8) -> u8 ensures result == x; { if x == 0 { 1 } else { x - 1 } }";
    let report = check(source, false);
    let d = &report.diagnostics[0];
    assert_eq!(&source[d.start..d.end], "result == x");
    let b = d.branch.as_ref().unwrap();
    assert_eq!(&source[b.guard.clone()], "x == 0");
    assert!(b.condition);
    assert_eq!(&source[b.selected.clone()], "1");
    assert_eq!(serde_json::to_value(&b.result).unwrap(), 1);
}

fn build(file: &str, baseline: &str, out: &Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_gilt"))
        .args([
            "build",
            file,
            "--baseline",
            baseline,
            "--target",
            "both",
            "--out",
        ])
        .arg(out)
        .output()
        .unwrap()
}

fn compare_targets(
    out: &Path,
    p: &syntax::Program,
    cases: &[(usize, Vec<u64>)],
) -> (String, String) {
    let mut inputs = String::new();
    let mut expected = String::new();
    let mut js = "import * as p from './program.mjs'; function check(call) { try { console.log(String(BigInt(call()))) } catch(e) { if(!e.message.startsWith('postcondition:')) throw e; console.log('rejected') } }\n".to_owned();
    for (index, values) in cases {
        let f = &p.functions[*index];
        let mut env = engine::Env::new();
        let mut args = Vec::new();
        inputs.push_str(&index.to_string());
        for ((name, ty), &v) in f.params.iter().zip(values) {
            inputs.push_str(&format!(" {v}"));
            let value = if *ty == syntax::Type::Bool {
                args.push((v != 0).to_string());
                engine::Value::Bool(v != 0)
            } else {
                args.push(format!("{v}n"));
                engine::Value::Number(v.into())
            };
            env.insert(name.clone(), value);
        }
        inputs.push('\n');
        js.push_str(&format!("check(() => p.{}({}));\n", f.name, args.join(",")));
        assert!(engine::admitted(f, &env, p).unwrap());
        let result = match engine::execute(f, &mut env, p).unwrap() {
            engine::Value::Bool(v) => u8::from(v).to_string(),
            engine::Value::Number(n) => n.to_string(),
        };
        expected.push_str(&format!("{result}\n"));
    }
    fs::write(out.join("cases.txt"), inputs).unwrap();
    let native = Command::new(out.join("program"))
        .stdin(fs::File::open(out.join("cases.txt")).unwrap())
        .output()
        .unwrap();
    assert!(native.status.success());
    assert_eq!(native.stdout, expected.as_bytes());
    fs::write(out.join("check.mjs"), &js).unwrap();
    assert_eq!(node_results(out), expected);
    (
        expected,
        fs::read_to_string(out.join("program.mjs")).unwrap(),
    )
}

fn node_results(out: &Path) -> String {
    let result = Command::new("node")
        .current_dir(out)
        .arg("check.mjs")
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    String::from_utf8(result.stdout).unwrap()
}

#[test]
#[ignore = "requires Z3, GCC and Node"]
fn equivalent_edits_and_shared_emitter_errors() {
    let temp = tempfile::tempdir().unwrap();
    let values = [0, 1 << 63, u64::MAX];
    let mut search = Vec::new();
    let mut transfers = Vec::new();
    for a in values {
        for b in values {
            for flag in [0, 1] {
                search.push((1, vec![a, b, flag]));
                for amount in [0, 1, 1 << 63, u64::MAX] {
                    for index in 0..4 {
                        transfers.push((index, vec![a, b, amount, flag]));
                    }
                }
            }
        }
    }
    let text = include_str!("../examples/browser-search/policy.vts");
    let policy = web::parse(text).unwrap();
    for reverse in [false, true] {
        let file = temp.path().join("policy.vts");
        let source = if reverse {
            text.replace(
                "return active && current === ticket;",
                "return current === ticket && active;",
            )
        } else {
            text.into()
        };
        fs::write(&file, source).unwrap();
        let out = temp.path().join(format!("policy-{reverse}"));
        let run = build(
            file.to_str().unwrap(),
            "examples/browser-search/policy.contracts.json",
            &out,
        );
        assert!(run.status.success(), "{run:?}");
        let (expected, js) = compare_targets(&out, &policy, &search);
        let broken = js
            .replace(
                "(v_active && (v_current === v_ticket))",
                "(v_current === v_ticket)",
            )
            .replace("((v_current === v_ticket) && v_active)", "v_active");
        fs::write(out.join("program.mjs"), broken).unwrap();
        let output = node_results(&out);
        assert_eq!(output.lines().count(), 18);
        assert_eq!(
            output.lines().filter(|s| *s == "rejected").count(),
            if reverse { 9 } else { 0 }
        );
        assert_eq!(
            output
                .lines()
                .zip(expected.lines())
                .filter(|(a, b)| *a != "rejected" && a != b)
                .count(),
            if reverse { 0 } else { 3 }
        );
    }
    let out = temp.path().join("transfer");
    let run = build(
        "examples/transfer.proof",
        "examples/transfer.contracts.json",
        &out,
    );
    assert!(run.status.success(), "{run:?}");
    let mut p = syntax::parse(include_str!("../examples/transfer.proof")).unwrap();
    engine::validate(&mut p).unwrap();
    compare_targets(&out, &p, &transfers);
}

#[test]
#[ignore = "requires Z3, GCC and Node"]
fn shared_source_builds_and_runs_both_targets() {
    let temp = tempfile::tempdir().unwrap();
    for (name, source, baseline, inputs, js, expected) in [
        (
            "transfer",
            "examples/transfer.proof",
            "examples/transfer.contracts.json",
            "1 18446744073709551615 0 7 1\n2 8 18446744073709551615 1 1\n",
            "import {debit, credit} from './program.mjs'; console.log(String(debit(18446744073709551615n,0n,7n,true))); console.log(String(credit(8n,18446744073709551615n,1n,true)));",
            "18446744073709551608\n18446744073709551615\n",
        ),
        (
            "search",
            "examples/browser-search/transitions.vts",
            "examples/browser-search/transitions.contracts.json",
            "0 18446744073709551615 0\n2 18446744073709551615 0\n",
            "import {startSearch} from './program.mjs'; const s=startSearch({epoch:18446744073709551615n,active:false}); console.log(String(s.epoch)); console.log(Number(s.accepted));",
            "18446744073709551615\n0\n",
        ),
    ] {
        let out = temp.path().join(name);
        let run = build(source, baseline, &out);
        assert!(run.status.success(), "{run:?}");
        let report: Value = serde_json::from_slice(&run.stdout).unwrap();
        assert_eq!(report["source_proof"]["status"], "passed");
        assert_eq!(report["executables_validated"], false);
        let mut child = Command::new(out.join("program"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(inputs.as_bytes())
            .unwrap();
        let native = child.wait_with_output().unwrap();
        assert!(native.status.success());
        assert_eq!(native.stdout, expected.as_bytes());
        let node = Command::new("node")
            .current_dir(&out)
            .args(["--input-type=module", "-e", js])
            .output()
            .unwrap();
        assert!(node.status.success(), "{node:?}");
        assert_eq!(node.stdout, native.stdout);
        assert!(!build(source, baseline, &out).status.success());
    }
    let bad = temp.path().join("bad.proof");
    fs::write(
        &bad,
        include_str!("../examples/transfer.proof").replace(
            "if can_transfer(sender, recipient, amount, authorized) { (sender - amount) }",
            "if false { (sender - amount) }",
        ),
    )
    .unwrap();
    let out = temp.path().join("rejected");
    let run = build(
        bad.to_str().unwrap(),
        "examples/transfer.contracts.json",
        &out,
    );
    assert!(!run.status.success());
    assert!(!out.exists());
    let report: Value = serde_json::from_slice(&run.stdout).unwrap();
    assert!(
        report["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["branch"]["condition"] == false)
    );
}

#[test]
#[ignore = "requires Z3, GCC and Node"]
fn shared_division_truncates_toward_zero() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("divide.gilt");
    let baseline = temp.path().join("trusted.json");
    let text = "fn half(x: u8) -> u8 ensures result == x / 2; ensures (0 - x) / 2 == 0 - result; ensures (0 - x) % 2 == 0 - (x % 2); { x / 2 }";
    fs::write(&source, text).unwrap();
    let program = gilt::syntax::parse(text).unwrap();
    fs::write(
        &baseline,
        serde_json::to_vec(&gilt::baseline::snapshot(&program)).unwrap(),
    )
    .unwrap();
    let out = temp.path().join("out");
    let run = build(source.to_str().unwrap(), baseline.to_str().unwrap(), &out);
    assert!(run.status.success(), "{run:?}");
    let run = Command::new("node").current_dir(out).args(["--input-type=module", "-e",
        "import {half} from './program.mjs'; for(let x=0n;x<256n;x++) if(half(x)!==x/2n) throw Error(x);"
    ]).output().unwrap();
    assert!(run.status.success(), "{run:?}");
}
