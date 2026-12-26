use gilt::{baseline, engine, symbolic, syntax};
use std::{
    fs,
    io::Write,
    process::{Command, Stdio},
};

const SWAP: &str = include_str!("../examples/tail.gilt");
const ADD: &str = "fn accumulate(n:u64,a:u64)->u64
requires n+a<=18446744073709551615;
ensures result==n+a;
decreases n;
{if n>0 {accumulate(n-1,a+1)} else {a}}";

#[test]
fn tail_shape_and_exhaustive_decrease() {
    let down = "fn down(n:u8)->u8 ensures result==0; decreases n; {if n==0 {n} else {down(n-1)}}";
    assert_eq!(gilt::check(down, false).status, "passed");
    let bad = gilt::check(&down.replace("n-1", "n"), false);
    assert_eq!(bad.diagnostics[0].code, "decreases");
    let intermediate = down.replace("result==0", "n!=1 || result==1");
    let mut program = syntax::parse(&format!("{intermediate} test call {{ down(2)==0 }}")).unwrap();
    engine::validate(&mut program).unwrap();
    assert_eq!(
        engine::eval(&program.tests[0].body, &Default::default(), &program, false)
            .unwrap_err()
            .code,
        "postcondition"
    );
    assert_eq!(syntax::format(SWAP).unwrap(), SWAP);
    for source in [
        down.replace("n-1", "down(n-1)"),
        down.replace("down(n-1)", "1+down(n-1)"),
        down.replace("decreases n;", ""),
        down.replace("decreases n;", "decreases other;"),
        down.replace("result==0", "result==down(0)"),
        down.replace("n==0", "down(n)==0"),
        down.replace("{n}", "{down(0)}"),
        "fn a(n:u8)->u8 { b(n) } fn b(n:u8)->u8 { a(n) }".into(),
    ] {
        assert!(
            engine::validate(&mut syntax::parse(&source).unwrap()).is_err(),
            "{source}"
        );
    }
    let contract =
        serde_json::to_string(&baseline::snapshot(&syntax::parse(SWAP).unwrap())).unwrap();
    assert!(
        baseline::compare(
            &syntax::parse(&SWAP.replace("decreases n", "decreases a")).unwrap(),
            &contract
        )
        .is_err()
    );
}

#[test]
#[ignore = "requires Z3"]
fn induction_requires_the_base_step_and_next_contract() {
    let solver = symbolic::solver_path();
    let weak =
        "fn down(n:u8)->u8 ensures n!=2 || result==0; decreases n; {if n==0 {0} else {down(n-1)}}";
    let source = format!("fn caller()->u8 {{down(2)}} {weak}");
    for mut verifier in [
        symbolic::Verifier::new(&solver),
        symbolic::Verifier::modular(&solver),
    ] {
        let run = verifier.prove(&source, None);
        assert_eq!(run.report.diagnostics[0].code, "contract-insufficient");
        assert_eq!(run.report.functions[1].status, "blocked");
    }
    for good in [
        ADD,
        SWAP,
        &format!("fn outer(x:u64)->u64 ensures result==x; {{swap(2,x,0)}}\n{SWAP}"),
    ] {
        let run = symbolic::prove(good, None, &solver);
        assert_eq!(run.report.status, "passed", "{:?}", run.report.diagnostics);
        let run = symbolic::Verifier::modular(&solver).prove(good, None);
        assert_eq!(run.report.status, "passed", "{:?}", run.report.diagnostics);
    }
    for bad in [
        ADD.replace("n-1", "n"),
        ADD.replace("n-1", "n-2"),
        ADD.replace("else {a}", "else {0}"),
        ADD.replace("a+1", "a"),
        ADD.replace("requires n+", "requires n!=1; requires n+"),
        SWAP.replace(", b, a)", ", a, b)"),
        SWAP.replace("n == 0", "n == 1"),
        "fn impossible(n:u8)->u8 ensures false; decreases n; {if n>0 {impossible(n-1)} else {0}}"
            .into(),
    ] {
        let run = symbolic::prove(&bad, None, &solver);
        assert_ne!(run.report.status, "passed", "{bad}");
        assert_eq!(run.report.functions[0].counterexample_query, "sat", "{bad}");
    }
}

#[test]
#[ignore = "requires GCC, Z3 and Node"]
fn a_million_steps_fit_on_a_small_stack() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let source = format!("{SWAP}\n{ADD}");
    let build = |text: &str, target: &str| {
        let file = root.join("input.gilt");
        fs::write(&file, text).unwrap();
        let trusted = baseline::snapshot(
            &syntax::parse(if target == "wasm" { SWAP } else { &source }).unwrap(),
        );
        fs::write(
            root.join("trusted.json"),
            serde_json::to_vec(&trusted).unwrap(),
        )
        .unwrap();
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(root)
            .args([
                "build",
                "input.gilt",
                "--baseline",
                "trusted.json",
                "--target",
                target,
                "--out",
                target,
            ])
            .output()
            .unwrap()
    };
    assert!(!build(&source.replace("n-1", "n"), "both").status.success());
    assert!(!root.join("both").exists());
    for (text, target) in [(&source[..], "both"), (SWAP, "wasm")] {
        let output = build(text, target);
        assert!(output.status.success(), "{output:?}");
    }
    let mut child = Command::new("sh")
        .current_dir(root)
        .args(["-c", "ulimit -s 256 && exec both/program"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut expected = String::new();
    for n in [0, 1, 2, 255, 1_000_000, 1_000_001] {
        let (mut a, mut b, mut acc) = (u64::MAX, 17, 5);
        for _ in 0..n {
            std::mem::swap(&mut a, &mut b);
            acc += 1;
        }
        writeln!(input, "0 {n} {} 17\n1 {n} 5", u64::MAX).unwrap();
        expected += &format!("{a}\n{acc}\n");
    }
    drop(input);
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout, expected.as_bytes());
    let js=Command::new("node").current_dir(root).args(["--stack-size=256","--input-type=module","-e",r#"
        import {swap,accumulate} from './both/program.mjs';
        import {readFileSync} from 'node:fs';
        const {instance} = await WebAssembly.instantiate(readFileSync('wasm/program.wasm'));
        const max=(1n<<64n)-1n;
        for(const n of [0n,1n,2n,255n,1000000n,1000001n]){
            const result=swap(n,max,17n);
            if(BigInt.asUintN(64,instance.exports.swap(n,max,17n))!==result) throw Error('wasm mismatch');
            console.log(String(result));
            console.log(String(accumulate(n,5n)));
        }
    "#]).output().unwrap();
    assert!(js.status.success(), "{js:?}");
    assert_eq!(js.stdout, expected.as_bytes());
}
