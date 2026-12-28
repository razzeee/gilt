use super::{ProofMode, Solver, model, queries, solve, solver_path};
use crate::{
    Diagnostic, engine,
    syntax::{self, Expr, Function, Kind, Program, Type},
};

fn obligations(program: &Program) -> Result<[Function; 2], Diagnostic> {
    let find = |name: &str| {
        program
            .functions
            .iter()
            .find(|f| f.name == name)
            .ok_or_else(|| {
                Diagnostic::new(
                    "induction-policy",
                    format!("missing function `{name}`"),
                    0,
                    0,
                )
            })
    };
    let initial = find("initial")?;
    let invariant = find("invariant")?;
    let admitted = find("admitted")?;
    let step = find("step")?;
    let invalid = |f: &Function, message: &str| {
        Diagnostic::new("induction-policy", message, f.name_start, f.header_end)
    };
    if let Some(f) = program.functions.iter().find(|f| f.decreases.is_some()) {
        return Err(invalid(f, "induction requires nonrecursive functions"));
    }
    let [(_, state), (_, event)] = step.params.as_slice() else {
        return Err(invalid(step, "expected step(state, event)"));
    };
    if ![state, event]
        .iter()
        .all(|ty| matches!(ty, Type::Bool | Type::U8 | Type::U64))
        || step.returns != *state
    {
        return Err(invalid(
            step,
            "step must take scalar inputs and return the state type",
        ));
    }
    for (f, types) in [
        (initial, &[*state][..]),
        (invariant, &[*state][..]),
        (admitted, &[*state, *event][..]),
    ] {
        if f.returns != Type::Bool || !f.params.iter().map(|(_, t)| t).eq(types) {
            return Err(invalid(
                f,
                "predicate must match the step input types and return bool",
            ));
        }
    }
    let name = |n: &str, ty: Type| Expr {
        kind: Kind::Name(n.into()),
        ty: Some(ty),
        start: 0,
        end: 0,
    };
    let call = |f: &Function, args| Expr {
        kind: Kind::Call(f.name.clone(), args),
        ty: Some(f.returns),
        start: f.body.start,
        end: f.body.end,
    };
    let s = name("state", *state);
    let args = vec![s.clone(), name("event", *event)];
    let mut base = step.clone();
    base.name = "induction_initial".into();
    base.params = vec![("state".into(), *state)];
    base.requires = vec![call(initial, vec![s.clone()])];
    base.body = s.clone();
    base.ensures = vec![call(invariant, vec![name("result", *state)])];
    let mut transition = base.clone();
    transition.name = "induction_step".into();
    transition.params.push(("event".into(), *event));
    transition.requires = vec![call(invariant, vec![s]), call(admitted, args.clone())];
    transition.body = call(step, args);
    Ok([base, transition])
}

pub struct Report {
    pub status: &'static str,
    pub state_type: Option<String>,
    pub event_type: Option<String>,
    pub initial: &'static str,
    pub step: &'static str,
    pub diagnostic: Option<Diagnostic>,
}

fn check(program: &Program, f: &Function) -> Result<Option<Diagnostic>, String> {
    let solver = Solver::new(&solver_path());
    let (domain, violation, _) = queries(program, f, ProofMode::Inline)?;
    match solve(&solver, &violation)?.as_str() {
        "sat" => {
            let (inputs, _) = model(program, &solver, &violation, &f.params)?;
            let mut diagnostic = engine::replay(f, &inputs, program)
                .ok_or("induction counterexample did not reproduce in the interpreter")?;
            if diagnostic.code == "execution-limit" {
                return Err(diagnostic.message);
            }
            diagnostic.counterexample = Some(inputs);
            if diagnostic.code == "postcondition" && diagnostic.start == f.ensures[0].start {
                if f.params.len() == 1 {
                    diagnostic.code = "initial-invariant".into();
                    diagnostic.message = "an initial state violates the invariant".into();
                } else {
                    diagnostic.code = "step-invariant".into();
                    diagnostic.message = "step returns a state outside the invariant".into();
                }
            }
            if f.params.len() == 2 {
                diagnostic
                    .message
                    .push_str(". The starting state may be unreachable.");
            }
            return Ok(Some(diagnostic));
        }
        "unsat" => (),
        _ => return Err("solver returned unknown for induction safety or preservation".into()),
    }
    match solve(&solver, &domain)?.as_str() {
        "sat" => Ok(None),
        "unsat" => {
            let guard = f.requires.last().unwrap();
            let (code, message) = if f.params.len() == 1 {
                ("empty-initial", "no state satisfies initial")
            } else {
                ("empty-step", "no invariant state admits any event")
            };
            Ok(Some(Diagnostic::new(code, message, guard.start, guard.end)))
        }
        _ => Err("solver returned unknown for domain existence".into()),
    }
}

pub fn prove(source: &str) -> Report {
    let mut report = Report {
        status: "failed",
        state_type: None,
        event_type: None,
        initial: "skipped",
        step: "skipped",
        diagnostic: None,
    };
    let result = (|| {
        let mut program = syntax::parse(source)?;
        engine::validate(&mut program)?;
        program.reject_u16("symbolic induction")?;
        let [base, step] = obligations(&program)?;
        report.state_type = Some(step.params[0].1.to_string());
        report.event_type = Some(step.params[1].1.to_string());
        for (f, status) in [(&base, &mut report.initial), (&step, &mut report.step)] {
            *status = "incomplete";
            if let Some(d) = check(&program, f).map_err(|e| {
                report.status = "incomplete";
                Diagnostic::new(
                    "proof-inconclusive",
                    e,
                    f.requires[0].start,
                    f.requires[0].end,
                )
            })? {
                *status = "failed";
                return Err(d);
            }
            *status = "passed";
        }
        Ok::<_, Diagnostic>(())
    })();
    report.diagnostic = result.err();
    if report.diagnostic.is_none() {
        report.status = "passed";
    }
    report
}
