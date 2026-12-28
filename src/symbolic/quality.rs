use super::{Encoder, ProofMode, Solver, and, model, range, solve};
use crate::{
    Diagnostic,
    engine::{self, Env, Value},
    syntax::{self, Function, Program, Type},
};
use serde::Serialize;
use std::{collections::BTreeMap, fmt::Write};

pub mod comparison;
mod influence;

#[derive(Serialize)]
pub struct Clause {
    pub kind: &'static str,
    pub start: usize,
    pub end: usize,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum Outcome {
    Multiple { inputs: Env, results: [Value; 2] },
    ExactlyOne,
    EmptyDomain,
    NoResult { inputs: Env },
    Incomplete { reason: String },
}

#[derive(Serialize)]
pub struct Finding {
    pub name: String,
    pub clauses: Vec<Clause>,
    #[serde(flatten)]
    pub advice: Option<influence::Advice>,
    #[serde(flatten)]
    pub outcome: Outcome,
}

impl Finding {
    pub fn has_advice(&self) -> bool {
        matches!(self.outcome, Outcome::Multiple { .. })
            || self.advice.as_ref().is_some_and(|a| {
                a.influence
                    .values()
                    .any(|effect| matches!(*effect, "absent" | "irrelevant"))
            })
    }
}

pub fn analyze(source: &str, solver: &str) -> Result<Vec<Finding>, Diagnostic> {
    let mut program = syntax::parse(source)?;
    engine::validate(&mut program)?;
    program.require_builtin_types("contract analysis")?;
    let solver = Solver::new(solver);
    let mut findings = Vec::new();
    for function in &program.functions {
        let clauses = [
            ("requires", &function.requires),
            ("ensures", &function.ensures),
        ]
        .into_iter()
        .flat_map(|(kind, expressions)| {
            expressions.iter().map(move |e| Clause {
                kind,
                start: e.start,
                end: e.end,
            })
        })
        .collect();
        let analysis = classify(&program, function, &solver).and_then(|outcome| {
            influence::analyze(&program, function, &solver).map(|advice| (outcome, advice))
        });
        let (outcome, advice) = match analysis {
            Ok((outcome, advice)) => (outcome, Some(advice)),
            Err(reason) => (Outcome::Incomplete { reason }, None),
        };
        findings.push(Finding {
            name: function.name.clone(),
            clauses,
            outcome,
            advice,
        });
    }
    Ok(findings)
}

fn encoder(program: &Program) -> Encoder<'_> {
    Encoder {
        program,
        induction: None,
        definitions: Vec::new(),
        result_sort: None,
        nodes: 0,
        mode: ProofMode::Inline,
        assumptions: Vec::new(),
        callees: Default::default(),
    }
}

fn domain(function: &Function) -> (String, BTreeMap<String, String>, &'static str) {
    let mut query = String::from("(set-logic ALL)\n(set-option :timeout 5000)\n");
    let mut env = BTreeMap::new();
    let mut constraints = Vec::new();
    for (i, (name, ty)) in function.params.iter().enumerate() {
        let symbol = format!("p{i}");
        let sort = if *ty == Type::Bool { "Bool" } else { "Int" };
        writeln!(query, "(declare-const {symbol} {sort})").unwrap();
        constraints.push(range(&symbol, *ty));
        env.insert(name.clone(), symbol);
    }
    writeln!(query, "(assert {})", and(constraints)).unwrap();
    let sort = if function.returns == Type::Bool {
        "Bool"
    } else {
        "Int"
    };
    (query, env, sort)
}

fn classify(program: &Program, function: &Function, solver: &Solver) -> Result<Outcome, String> {
    let mut encoder = encoder(program);
    let mut params = function.params.clone();
    let answers = ["$first", "$second"];
    params.extend(answers.map(|name| (name.into(), function.returns)));
    let (mut query, mut env, sort) = domain(function);
    let pre = encoder.contracts(&function.requires, &env)?;
    encoder.result_sort = Some(sort);
    env.insert("result".into(), "r".into());
    let post = encoder.contracts(&function.ensures, &env)?;
    let legal = and([range("r", function.returns), post.safe, post.value]);
    if !encoder.callees.is_empty() {
        return Err("contracts that call recursive functions are unsupported".into());
    }
    writeln!(
        query,
        "{}\n(assert {})\n(define-fun legal ((r {sort})) Bool {legal})",
        encoder.definitions.join("\n"),
        and([pre.safe, pre.value])
    )
    .unwrap();
    let first = function.params.len();
    let second = first + 1;
    let pair = format!(
        "{query}(declare-const p{first} {sort})\n(declare-const p{second} {sort})\n\
         (assert (and (distinct p{first} p{second}) (legal p{first}) (legal p{second})))\n(check-sat)\n"
    );
    if satisfiable(solver, &pair, "uniqueness")? {
        let (mut inputs, _) = model(program, solver, &pair, &params)?;
        let results = answers.map(|name| inputs.remove(name).unwrap());
        replay(program, function, &inputs, &results)?;
        return Ok(Outcome::Multiple { inputs, results });
    }
    if !satisfiable(solver, &format!("{query}(check-sat)\n"), "admission")? {
        return Ok(Outcome::EmptyDomain);
    }
    let missing = format!("{query}(assert (forall ((r {sort})) (not (legal r))))\n(check-sat)\n");
    if satisfiable(solver, &missing, "existence")? {
        let (inputs, _) = model(program, solver, &missing, &function.params)?;
        if !engine::admitted(function, &inputs, program).map_err(|e| e.message)? {
            return Err("model needs an admitted input".into());
        }
        return Ok(Outcome::NoResult { inputs });
    }
    Ok(Outcome::ExactlyOne)
}

fn satisfiable(solver: &Solver, query: &str, check: &str) -> Result<bool, String> {
    match solve(solver, query)
        .map_err(|e| format!("{check}: {e}"))?
        .as_str()
    {
        "sat" => Ok(true),
        "unsat" => Ok(false),
        _ => Err(format!("{check}: solver returned unknown or timed out")),
    }
}

fn replay(
    program: &Program,
    function: &Function,
    inputs: &Env,
    results: &[Value; 2],
) -> Result<(), String> {
    if results[0] == results[1]
        || !engine::admitted(function, inputs, program).map_err(|e| e.message)?
    {
        return Err("model needs distinct results for an admitted input".into());
    }
    let mut env = inputs.clone();
    for result in results {
        env.insert("result".into(), result.clone());
        for clause in &function.ensures {
            if engine::eval(clause, &env, program, true).map_err(|e| e.message)?
                != Value::Bool(true)
            {
                return Err(format!(
                    "model violates ensures at bytes {}..{}",
                    clause.start, clause.end
                ));
            }
        }
    }
    Ok(())
}
