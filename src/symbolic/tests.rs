use super::*;
use std::fmt::Write;

#[test]
#[ignore = "requires Z3; set GILT_TEST_CVC5 to compare cvc5 models"]
fn replay_solver_models_at_integer_boundaries() {
    for (source, expected) in [
        (include_str!("../../examples/broken.proof"), 255),
        (
            "fn identity(x:u64)->u64 ensures result==x; {if x==18446744073709551615 {0} else {x}}",
            u64::MAX,
        ),
    ] {
        let mut program = crate::syntax::parse(source).unwrap();
        engine::validate(&mut program).unwrap();
        let f = &program.functions[0];
        let (_, violation, _) = queries(&program, f, ProofMode::Inline).unwrap();
        let (inputs, query) = model(
            &program,
            &Solver::new(&solver_path()),
            &violation,
            &f.params,
        )
        .unwrap();
        let check = |inputs: Env| {
            assert_eq!(inputs["x"], Value::Number(expected.into()));
            assert!(engine::replay(f, &inputs, &program).is_some());
        };
        check(inputs);
        if let Ok(path) = std::env::var("GILT_TEST_CVC5") {
            let output = process(
                &path,
                &["--lang=smt2", "--produce-models", "--tlimit-per=5000"],
                &query.replace("(set-option :timeout 5000)\n", ""),
            )
            .unwrap();
            check(decode_model(&program, &output, &f.params).unwrap());
        }
    }
}

#[test]
#[ignore = "requires Z3"]
fn symbolic_paths_include_every_concrete_byte_state() {
    let mut program =
        crate::syntax::parse("fn step(x:u8) -> u8 { if x < 128 { x * 2 } else { 255 - x } }")
            .unwrap();
    engine::validate(&mut program).unwrap();
    let f = &program.functions[0];
    let Kind::If(guard, yes, no) = &f.body.kind else {
        unreachable!()
    };
    let mut encoder = Encoder {
        program: &program,
        induction: None,
        definitions: Vec::new(),
        result_sort: None,
        nodes: 0,
        mode: ProofMode::Inline,
        assumptions: Vec::new(),
        callees: BTreeSet::new(),
    };
    let names = BTreeMap::from([("x".into(), "x".into())]);
    let branch = encoder.term(guard, &names, false).unwrap();
    let body = encoder.term(&f.body, &names, false).unwrap();
    let mut query = format!(
        "(declare-const x Int)\n{}\n",
        encoder.definitions.join("\n")
    );
    for x in 0..=u8::MAX {
        let env = Env::from([("x".into(), Value::Number(x.into()))]);
        let Value::Bool(condition) = engine::eval(guard, &env, &program, false).unwrap() else {
            unreachable!()
        };
        let arm = if condition { yes } else { no };
        let Value::Number(value) = engine::eval(arm, &env, &program, false).unwrap() else {
            unreachable!()
        };
        assert_eq!(condition, x < 128);
        assert_eq!(value, BigInt::from(if x < 128 { x * 2 } else { 255 - x }));
        writeln!(
            query,
            "(push 1)\n(assert (and (= x {x}) {} (= {} {condition}) {} (= {} {value})))\n(check-sat)\n(pop 1)",
            branch.safe, branch.value, body.safe, body.value
        ).unwrap();
    }
    let solve = |text| process(&solver_path(), &["-in", "-smt2"], text).unwrap();
    assert_eq!(solve(&query), "sat\n".repeat(256));
    let mutant = query.replace("(< ", "(<= ");
    assert_eq!(
        solve(&mutant),
        format!("{}unsat\n{}", "sat\n".repeat(128), "sat\n".repeat(127))
    );
}
