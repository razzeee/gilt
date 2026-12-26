use std::{
    fs,
    process::{Command, Output},
};

fn run(body: &str) -> Output {
    run_input(body, b"before\nmatch\0line\nmatch")
}

fn run_input(body: &str, input: &[u8]) -> Output {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(dir.join("app.gilt"), format!("program {{ {body} }}")).unwrap();
    fs::write(dir.join("input"), input).unwrap();
    let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir)
        .args(["runtime", "app.gilt", "--out", "out"])
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    let report: serde_json::Value = serde_json::from_slice(&build.stdout).unwrap();
    assert_eq!(report["evidence_kind"], "runtime-checks-only");
    assert!(report["source_proof"].is_null());
    Command::new(dir.join("out/program"))
        .current_dir(dir)
        .args(["input", "3"])
        .output()
        .unwrap()
}

#[test]
fn lines_cross_buffers_and_restart_at_the_next_file() {
    let mut input = b"\nfirst\n".to_vec();
    input.resize(65534, b'x');
    input.extend_from_slice(b"needle\0");
    input.resize(196607, b'y');
    input.extend_from_slice(b"\nlast");
    let out = run_input(
        r#"
        lines(1) { emit; }
        lines(1) { if find(0,"needle") < length { print(find(0,"needle")); } }
    "#,
        &input,
    );
    assert!(out.status.success());
    input.extend_from_slice(b"65527\n");
    assert_eq!(out.stdout, input);
}

#[test]
fn literal_search_checks_candidates_and_vector_tails() {
    let mut input = String::new();
    let mut expected = String::new();
    for offset in 0..65 {
        let line = format!("abc{}axcabcabc", "x".repeat(offset));
        input.push_str(&format!("{line}\n"));
        expected.push_str(&format!("{}\n{}\n", offset + 6, line.len()));
    }
    let out = run_input(
        r#"lines(1) { print(find(1,"abc")); print(find(1,"azc")); }"#,
        input.as_bytes(),
    );
    assert!(out.status.success());
    assert_eq!(out.stdout, expected.as_bytes());
}

#[test]
fn arrays_and_lines() {
    let out = run(r#"
        let a[3]; let i = 0;
        while i < arg(2) { a[i] = i * 2; i = i + 1; }
        assert(a[2] == 4 && arg_is(1, "input"));
        print(a[0] + a[1] + a[2]);
        lines(1) { if find(0,"match") < length && byte(0) == 109 { emit; } }
    "#);
    assert!(out.status.success());
    assert_eq!(out.stdout, b"6\nmatch\0line\nmatch");
}

#[test]
fn traps() {
    for (body, msg) in [
        ("let a[2]; a[2] = 1;", "index"),
        ("print(0-1);", "underflow"),
        ("print(18446744073709551615+1);", "overflow"),
        ("print(1/0);", "division"),
        ("lines(1) { print(byte(length)); }", "index"),
    ] {
        let out = run(body);
        assert_eq!(out.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&out.stderr).contains(msg));
    }
}

#[test]
fn dialect_boundary() {
    assert!(gilt::syntax::parse("program { print(1); }").is_err());
    for source in [
        "fn f() -> u8 { 1 }",
        "program { emit; }",
        "program { let a[0]; }",
        "program { if 1 { let x = 1; } print(x); }",
        "program { print(1); } extra",
        "program { let x = x; }",
        "program { let x = 1; x[0] = 2; }",
    ] {
        assert!(gilt::runtime::emit(source).is_err(), "{source}");
    }
}

const FILL: &str = include_str!("../examples/array_fill.gilt");

#[test]
fn rejects_unsupported_proofs_before_invoking_solver() {
    for body in [
        "while 1 {}",
        "while 1 invariant 1; {}",
        "while 1 decreases 1; {}",
        "lines(1) { emit; }",
        "let i = 1; print(arg(i));",
        "assert(arg_is(1,\"x\"));",
        "let i = 0; while i invariant forall i < 2: 1; decreases i; {}",
        "print(1);",
    ] {
        assert!(
            gilt::runtime::verify(&format!("program {{ {body} }}")).is_err(),
            "{body}"
        );
    }
}

#[test]
#[ignore = "requires Z3"]
fn verified_build_preserves_runtime_checks_and_blocks_bad_output() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let compile = |src: &str, out: &str| {
        fs::write(dir.join("app.gilt"), src).unwrap();
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args(["runtime", "app.gilt", "--verify", "--out", out])
            .output()
            .unwrap()
    };
    let build = compile(FILL, "verified");
    assert!(build.status.success(), "{build:?}");
    let report: serde_json::Value = serde_json::from_slice(&build.stdout).unwrap();
    assert_eq!(report["source_proof"]["loops"], 1);
    assert_eq!(
        report["source_proof"]["u64_arguments"],
        serde_json::json!([1, 2])
    );
    assert_eq!(report["executables_validated"], false);
    assert_eq!(
        fs::read_to_string(dir.join("verified/program.c")).unwrap(),
        gilt::runtime::emit(FILL).unwrap()
    );
    for (count, probe, expected) in [
        (0, 0, 0),
        (1, 0, 1),
        (255, 255, 0),
        (256, 255, 256),
        (257, 255, 0),
    ] {
        let out = Command::new(dir.join("verified/program"))
            .args([count.to_string(), probe.to_string()])
            .output()
            .unwrap();
        assert!(out.status.success());
        assert_eq!(out.stdout, format!("{expected}\n").as_bytes());
    }
    let bad = compile(
        &FILL.replace("values[i] = i + 1", "values[i] = i"),
        "broken",
    );
    assert!(!bad.status.success());
    assert!(!dir.join("broken").exists());
    assert!(String::from_utf8_lossy(&bad.stdout).contains("invariant after an iteration"));
}

#[test]
#[ignore = "requires Z3"]
fn inductive_failures() {
    for (body, label) in [
        (
            "let i=0; while i<4 invariant i>0; decreases 4-i; {i=i+1;}",
            "on entry",
        ),
        (
            "let i=0; while i<4 invariant i<=4; decreases 4-i; {i=i;}",
            "strict decrease",
        ),
        (
            "let i=0; while i<4 invariant i<=4; decreases 4-i; {if arg(1) {i=i+1;}}",
            "strict decrease",
        ),
        (
            "let a[4]; let i=0; while i<=4 invariant i<=5; decreases 5-i; {a[i]=1; i=i+1;}",
            "bounds",
        ),
        ("let a[4]; print(a[arg(1)]);", "bounds"),
        ("let i=arg(1); print(i+1);", "u64 range"),
        ("let i=arg(1); print(1/i);", "nonzero divisor"),
        (
            "let i=0; while i<2 invariant i<=2; decreases i; {i=i+1;}",
            "strict decrease",
        ),
        ("let x=0; if arg(1) { x=1; } assert(x==0);", "assertion"),
        (
            "let a[2]; let i=0; while i<2 invariant i<=2; invariant forall j < i: a[j]==1; decreases 2-i; {a[0]=1; i=i+1;}",
            "invariant after",
        ),
        (
            "let a[2]; while 0 invariant forall j < 3: a[j]==0; decreases 1; {}",
            "bounds",
        ),
        (
            "let a[2]; while 0 invariant forall j < 2: a[j]==1; decreases 1; {}",
            "on entry",
        ),
        (
            "let a[2]; let i=0; while i<2 invariant i<=2; decreases 2-i; {a[i]=1; i=i+1;} assert(a[1]==0);",
            "assertion",
        ),
    ] {
        let e = gilt::runtime::verify(&format!("program {{ {body} }}")).unwrap_err();
        assert!(e.message.contains(label), "{body}: {}", e.message);
    }
}

#[test]
#[ignore = "requires Z3"]
fn nested_loops_and_quantified_bounds() {
    let src = r#"program {
        let a[4]; let i=0;
        while i<4
            invariant i<=4;
            invariant forall k < 4: k>=i || a[k]==k;
            decreases 4-i;
        {
            let j=0;
            while j<i invariant j<=i; decreases i-j; {j=j+1;}
            a[i]=j;
            i=i+1;
        }
        assert(a[3]==3);
        assert(arg(1)==0 || arg(1)/arg(1)==1);
        assert(arg(1)>=4 || a[arg(1)]==arg(1));
    }"#;
    let (_, proof) = gilt::runtime::verify(src).unwrap();
    assert_eq!(proof["loops"], 2);
}
