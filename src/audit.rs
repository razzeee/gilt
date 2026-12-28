use crate::{
    Diagnostic, Report,
    engine::{self, Env, Value},
    syntax::{self, Expr, Kind, Type},
};
use serde::Serialize;

#[derive(Serialize)]
pub struct Audit {
    pub status: &'static str,
    pub checked: Vec<String>,
    pub skipped: Vec<String>,
    pub diagnostics: Vec<Diagnostic>,
    pub hints: Vec<Hint>,
}

#[derive(Serialize)]
pub struct Hint {
    function: String,
    clause: String,
    also_holds: String,
    permitted_input: u8,
    permitted_result: u8,
}

fn comparison(expr: &Expr) -> bool {
    let atom = |e: &Expr| matches!(e.kind, Kind::Name(_) | Kind::Number(_));
    matches!(&expr.kind, Kind::Binary(op, a, b)
        if matches!(op.as_str(), "=="|"!="|"<"|">"|"<="|">=") && atom(a) && atom(b))
}

pub fn audit(source: &str) -> Audit {
    let _time = crate::profile::span("audit");
    let mut report = Audit {
        status: "failed",
        checked: vec![],
        skipped: vec![],
        diagnostics: vec![],
        hints: vec![],
    };
    let mut program = match syntax::parse(source) {
        Ok(p) => p,
        Err(e) => {
            report.diagnostics.push(e);
            return report;
        }
    };
    if let Err(e) = engine::validate(&mut program) {
        report.diagnostics.push(e);
        return report;
    }
    for f in &program.functions {
        if !matches!(f.params.as_slice(), [(_, Type::U8)])
            || f.returns != Type::U8
            || !engine::dependencies(f).is_empty()
            || !f.requires.iter().chain(&f.ensures).all(comparison)
            || !f
                .ensures
                .iter()
                .any(|e| matches!(&e.kind, Kind::Binary(op,_,_) if op == ">=" || op == "<="))
        {
            report.skipped.push(f.name.clone());
            continue;
        }
        let mut single = syntax::Program {
            functions: vec![f.clone()],
            ..Default::default()
        };
        let mut original = Report::default();
        engine::verify(&single, &mut original);
        if original.status != "passed" {
            report.diagnostics.extend(original.diagnostics);
            continue;
        }
        report.checked.push(f.name.clone());
        for (index, clause) in f.ensures.iter().enumerate() {
            let mut stronger = clause.clone();
            let Kind::Binary(op, _, _) = &mut stronger.kind else {
                continue;
            };
            if op != ">=" && op != "<=" {
                continue;
            }
            *op = "==".into();
            single.functions[0].ensures[index] = stronger.clone();
            let mut candidate = Report::default();
            engine::verify(&single, &mut candidate);
            single.functions[0].ensures[index] = clause.clone();
            if candidate.status != "passed" {
                continue;
            }
            let mut env = Env::new();
            'inputs: for input in 0..=u8::MAX {
                env.insert(f.params[0].0.clone(), Value::Number(input.into()));
                if !matches!(engine::admitted(f, &env, &program), Ok(true)) {
                    continue;
                }
                for result in 0..=u8::MAX {
                    env.insert("result".into(), Value::Number(result.into()));
                    let holds = |e: &Expr| {
                        matches!(engine::eval(e, &env, &program, true), Ok(Value::Bool(true)))
                    };
                    if f.ensures.iter().all(holds) && !holds(&stronger) {
                        report.hints.push(Hint {
                            function: f.name.clone(),
                            clause: clause.to_string(),
                            also_holds: stronger.to_string(),
                            permitted_input: input,
                            permitted_result: result,
                        });
                        break 'inputs;
                    }
                }
            }
        }
    }
    if report.diagnostics.is_empty() {
        report.status = "completed";
    }
    report
}
