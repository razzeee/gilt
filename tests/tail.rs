use gilt::{baseline, engine, symbolic, syntax};
use std::{
    fs,
    io::Write,
    process::{Command, Stdio},
};

const SWAP: &str = include_str!("../examples/tail.gilt");
const SIGNED_SWAP: &str = include_str!("fixtures/signed_swap.gilt");
const ADD: &str = "fn accumulate(n:u64,a:u64)->u64
requires n+a<=18446744073709551615;
ensures result==n+a;
decreases n;
{if n>0 {accumulate(n-1,a+1)} else {a}}";

#[test]
fn tail_updates_read_both_old_signed_arguments() {
    for width in ["u16", "u32"] {
        let source = SIGNED_SWAP.replace("u32", width);
        for (n, expected) in [(1, i64::MAX), (2, i64::MIN)] {
            let source = format!(
                "{source} test exchange {{ swap({n}, -9223372036854775808, 9223372036854775807) == {expected} }}"
            );
            let mut program = syntax::parse(&source).unwrap();
            engine::validate(&mut program).unwrap();
            assert_eq!(
                engine::eval(&program.tests[0].body, &Default::default(), &program, false).unwrap(),
                engine::Value::Bool(true)
            );
        }
    }
}

#[test]
fn signed_measures_point_to_the_decreases_clause() {
    for width in ["i8", "i16", "i32", "i64"] {
        let source = SIGNED_SWAP.replace("u32", width);
        let error = engine::validate(&mut syntax::parse(&source).unwrap()).unwrap_err();
        assert_eq!(error.code, "unsupported");
        assert_eq!(&source[error.start..error.end], "decreases n;");
        assert!(error.message.contains("unsigned"));
    }
}

#[test]
#[ignore = "requires Z3"]
fn wide_decrease_proofs_replay_a_stalled_step() {
    let solver = symbolic::solver_path();
    for (width, max) in [("u16", u32::from(u16::MAX)), ("u32", u32::MAX)] {
        let source = SIGNED_SWAP.replace("u32", width);
        let step = format!("if n == {max} {{ n }} else {{ n - 1 }}");
        let stalled = source.replace("n - 1", &step);
        for mut verifier in [
            symbolic::Verifier::new(&solver),
            symbolic::Verifier::modular(&solver),
        ] {
            let good = verifier.prove(&source, None).report;
            assert_eq!(good.status, "passed", "{:?}", good.diagnostics);
            let bad = verifier.prove(&stalled, None).report;
            let error = &bad.diagnostics[0];
            assert_eq!(error.code, "decreases", "{error:?}");
            assert!(bad.functions[0].counterexample_replayed);
            assert_eq!(&stalled[error.start..error.end], step);
            assert_eq!(
                error.counterexample.as_ref().unwrap()["n"],
                engine::Value::Number(max.into())
            );
        }
    }
}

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

fn build_swap(
    dir: &std::path::Path,
    reviewed: &str,
    source: &str,
    out: &str,
    flags: &[&str],
) -> std::process::Output {
    let trusted = baseline::snapshot(&syntax::parse(reviewed).unwrap());
    fs::write(
        dir.join("trusted.json"),
        serde_json::to_vec(&trusted).unwrap(),
    )
    .unwrap();
    fs::write(dir.join("swap.gilt"), source).unwrap();
    Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir)
        .args([
            "build",
            "swap.gilt",
            "--baseline",
            "trusted.json",
            "--out",
            out,
        ])
        .args(flags)
        .output()
        .unwrap()
}

#[test]
#[ignore = "requires GCC, Z3 and Node"]
fn signed_swaps_keep_both_old_values_on_a_small_stack() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let c_swap = SIGNED_SWAP.replace("u32", "u64");
    let input = dir.join("input");
    fs::write(&input, "0 1000001 -9223372036854775808 9223372036854775807\n0 1000000 -9223372036854775808 9223372036854775807\n").unwrap();
    for (out, reviewed, flags) in [
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        ("direct", SIGNED_SWAP, &["--backend", "direct"][..]),
        ("c", c_swap.as_str(), &["--backend", "c"][..]),
        (
            "modules",
            SIGNED_SWAP,
            &["--target", "web", "--target", "wasm"][..],
        ),
    ] {
        let stalled = reviewed.replace("n - 1", "n");
        let failed = build_swap(dir, reviewed, &stalled, out, flags);
        assert_eq!(failed.status.code(), Some(1), "{failed:?}");
        let report: serde_json::Value = serde_json::from_slice(&failed.stdout).unwrap();
        assert_eq!(report["diagnostics"][0]["code"], "decreases", "{report}");
        assert!(!dir.join(out).exists());
        let built = build_swap(dir, reviewed, reviewed, out, flags);
        assert!(built.status.success(), "{built:?}");
        if out == "modules" {
            let host = r#"
                import assert from 'node:assert/strict';
                import {readFileSync} from 'node:fs';
                import {swap} from './modules/program.mjs';
                const {instance} = await WebAssembly.instantiate(readFileSync('modules/program.wasm'));
                for (const run of [swap, instance.exports.swap]) {
                    assert.equal(run(1000001, -9223372036854775808n, 9223372036854775807n), 9223372036854775807n);
                    assert.equal(run(1000000, -9223372036854775808n, 9223372036854775807n), -9223372036854775808n);
                }
            "#;
            let run = Command::new("node")
                .current_dir(dir)
                .args(["--stack-size=256", "--input-type=module", "-e", host])
                .output()
                .unwrap();
            assert!(run.status.success(), "{run:?}");
        } else {
            let run = Command::new("sh")
                .current_dir(dir)
                .args(["-c", &format!("ulimit -s 256 && exec {out}/program")])
                .stdin(fs::File::open(&input).unwrap())
                .output()
                .unwrap();
            assert!(run.status.success(), "{run:?}");
            assert_eq!(run.stdout, b"9223372036854775807\n-9223372036854775808\n");
        }
    }
}

#[test]
#[ignore = "requires GCC"]
fn native_signed_steps_trap_even_when_a_stalled_call_would_return() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let mut program = syntax::parse(include_str!("fixtures/stalled_signed_step.gilt")).unwrap();
    engine::validate(&mut program).unwrap();
    fs::write(dir.join("step.c"), gilt::native::emit(&program).unwrap()).unwrap();
    let gcc = Command::new("gcc")
        .current_dir(dir)
        .args(["step.c", "-o", "step"])
        .output()
        .unwrap();
    assert!(gcc.status.success(), "{gcc:?}");
    let run = |name: &str| {
        let input = dir.join("input");
        fs::write(&input, "0 0 65535 -42\n0 1 65535 -42\n").unwrap();
        let result = Command::new(dir.join(name))
            .stdin(fs::File::open(input).unwrap())
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(3), "{result:?}");
        assert_eq!(result.stdout, b"-42\n");
    };
    run("step");
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        use std::os::unix::fs::PermissionsExt;
        let direct = dir.join("direct");
        fs::write(&direct, gilt::runtime::direct(&program).unwrap()).unwrap();
        fs::set_permissions(direct, fs::Permissions::from_mode(0o700)).unwrap();
        run("direct");
    }
}

#[test]
#[ignore = "requires GCC, Clang and Z3"]
fn unsupported_signed_swaps_leave_no_artifacts() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let c = build_swap(dir, SIGNED_SWAP, SIGNED_SWAP, "c", &["--backend", "c"]);
    assert_eq!(c.status.code(), Some(1), "{c:?}");
    let report: serde_json::Value = serde_json::from_slice(&c.stdout).unwrap();
    let error = &report["diagnostics"][0];
    assert_eq!(error["code"], "unsupported", "{report}");
    assert!(error["message"].as_str().unwrap().contains("u32"));
    assert!(!dir.join("c").exists());
    for (backend, source) in [
        ("llvm", SIGNED_SWAP.to_owned()),
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        (
            "direct",
            format!("{SIGNED_SWAP}\nfn identity(x:i64)->i64 {{ x }}"),
        ),
    ] {
        let failed = build_swap(dir, &source, &source, backend, &["--backend", backend]);
        assert_eq!(failed.status.code(), Some(2), "{failed:?}");
        let start = source.find("decreases n;").unwrap();
        let message = format!(
            "{backend}: unsupported decreases in `swap` at bytes {start}..{}",
            start + "decreases n;".len()
        );
        assert!(
            String::from_utf8_lossy(&failed.stderr).contains(&message),
            "{failed:?}"
        );
        assert!(!dir.join(backend).exists());
    }
}

#[test]
#[ignore = "requires GCC, Z3 and Node"]
fn a_million_steps_fit_on_a_small_stack() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let source = format!("{SWAP}\n{ADD}");
    let build = |text: &str, reviewed: &str, flags: &[&str]| {
        let file = root.join("input.gilt");
        fs::write(&file, text).unwrap();
        let trusted = baseline::snapshot(&syntax::parse(reviewed).unwrap());
        fs::write(
            root.join("trusted.json"),
            serde_json::to_vec(&trusted).unwrap(),
        )
        .unwrap();
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(root)
            .args(["build", "input.gilt", "--baseline", "trusted.json"])
            .args(flags)
            .output()
            .unwrap()
    };
    let dual = &["--target", "native", "--target", "web", "--out", "dual"][..];
    let faulty = source.replace("n-1", "n");
    assert!(!build(&faulty, &source, dual).status.success());
    assert!(!root.join("dual").exists());
    for (text, flags) in [
        (&source[..], dual),
        (SWAP, &["--target", "wasm", "--out", "wasm"]),
    ] {
        let output = build(text, text, flags);
        assert!(output.status.success(), "{output:?}");
    }
    let mut child = Command::new("sh")
        .current_dir(root)
        .args(["-c", "ulimit -s 256 && exec dual/program"])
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
        import {swap,accumulate} from './dual/program.mjs';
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
