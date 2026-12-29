use super::{Block, Diagnostic, Expr, Invariant, Parsed, Step};
use crate::{baseline, symbolic};
use std::collections::{BTreeMap, BTreeSet};

const ARRAY: &str = "(Array Int Int)";
const MAX: u64 = u64::MAX;

#[derive(Clone)]
struct State {
    path: String,
    values: BTreeMap<String, String>,
    arrays: BTreeMap<String, (usize, u64)>,
    slices: BTreeMap<String, (String, String)>,
}

impl State {
    fn sort(&self, name: &str) -> &'static str {
        if self.arrays.contains_key(name) {
            ARRAY
        } else {
            "Int"
        }
    }
}

#[derive(Default)]
struct Proof {
    pending_helpers: BTreeSet<usize>,
    quantified: Option<Vec<String>>,
    query: String,
    next: usize,
    args: BTreeSet<u64>,
    goals: Vec<(usize, &'static str)>,
    at: usize,
    loops: usize,
}

fn diagnostic(at: usize, msg: &str) -> Diagnostic {
    Diagnostic::new("runtime-proof", msg, at, at + 1)
}

fn obligations(program: &Block) -> Parsed<Proof> {
    let mut p = Proof {
        query: "(set-logic ALL)\n(set-option :timeout 3000)\n".into(),
        ..Proof::default()
    };
    let initial = State {
        path: "true".into(),
        values: BTreeMap::new(),
        arrays: BTreeMap::new(),
        slices: BTreeMap::new(),
    };
    p.block(&mut initial.clone(), program)?;
    while let Some(id) = p.pending_helpers.pop_last() {
        p.block(&mut initial.clone(), &program.helpers[id])?;
    }
    if p.goals.is_empty() {
        return Err(diagnostic(0, "no proof obligations; add an assertion"));
    }
    Ok(p)
}

#[test]
#[ignore = "requires Z3; set GILT_TEST_CVC5 to compare quantified queries"]
fn quantified_fill_detects_a_skipped_slot() {
    let source = "program {
        let a[4]; let i=0;
        while i<4 invariant i<=4; invariant forall j < i: a[j]==1;
            decreases 4-i; {a[i]=1; i=i+1;}
        assert(a[3]==1);
    }";
    for (index, valid) in [("i", true), ("0", false)] {
        let program = super::parse(&source.replace("a[i]", &format!("a[{index}]"))).unwrap();
        let p = obligations(&program).unwrap();
        let z3 = symbolic::process(&symbolic::solver_path(), &["-in", "-smt2"], &p.query).unwrap();
        assert_eq!(z3.lines().count(), p.goals.len());
        assert!(z3.lines().all(|a| matches!(a, "sat" | "unsat")));
        assert_eq!(z3.lines().all(|a| a == "unsat"), valid);
        if let Ok(path) = std::env::var("GILT_TEST_CVC5") {
            let other = symbolic::process(
                &path,
                &[
                    "--lang=smt2",
                    "--incremental",
                    "--arrays-exp",
                    "--tlimit-per=3000",
                ],
                &p.query.replace("(set-option :timeout 3000)\n", ""),
            )
            .unwrap();
            assert!(other.lines().eq(z3.lines()), "{other:?} vs {z3:?}");
        }
    }
}

pub(super) fn verify(program: &Block) -> Parsed<serde_json::Value> {
    let p = obligations(program)?;
    let output = symbolic::process(&symbolic::solver_path(), &["-in", "-smt2"], &p.query)
        .map_err(|e| diagnostic(0, &e))?;
    let mut answers = output.lines();
    for (at, label) in &p.goals {
        match answers.next() {
            Some("unsat") => (),
            Some("sat") => {
                return Err(diagnostic(
                    *at,
                    &format!("cannot prove {label}; check the code and loop invariants"),
                ));
            }
            Some("unknown") => {
                return Err(diagnostic(*at, &format!("solver inconclusive for {label}")));
            }
            _ => return Err(diagnostic(*at, "invalid or incomplete solver response")),
        }
    }
    if answers.next().is_some() {
        return Err(diagnostic(0, "unexpected solver output"));
    }
    let mut report = serde_json::json!({"status":"passed","loops":p.loops,"obligations":p.goals.len(),
        "u64_arguments":p.args,"query_sha256":baseline::hash(&p.query),
        "properties":["array-bounds","u64-arithmetic","assertions","loop-termination"]});
    if !program.imports.is_empty() {
        report["imports"] = program.imports.as_slice().into();
        report["required_services"] = program.required_services().into();
    }
    Ok(report)
}

fn writes(block: &Block, names: &mut BTreeSet<String>) {
    for (_, step) in &block.steps {
        match step {
            Step::Assign(Expr::Var(n) | Expr::Index(n, ..), ..) => {
                names.insert(n.clone());
            }
            Step::Loop(_, _, _, body) | Step::Slice(_, body) => writes(body, names),
            Step::If(_, yes, no) => {
                writes(yes, names);
                if let Some(no) = no {
                    writes(no, names)
                }
            }
            _ => (),
        }
    }
}

impl Proof {
    fn fresh(&mut self, sort: &str) -> String {
        self.next += 1;
        let name = format!("v{}", self.next);
        self.query += &format!("(declare-const {name} {sort})\n");
        name
    }
    fn bind(&mut self, sort: &str, value: &str) -> String {
        if let Some(bindings) = &mut self.quantified {
            let name = format!("local{}", bindings.len());
            bindings.push(format!("(let (({name} {value})) "));
            return name;
        }
        let name = self.fresh(sort);
        self.query += &format!("(assert (= {name} {value}))\n");
        name
    }
    fn assume(&mut self, s: &mut State, condition: &str) {
        s.path = self.bind("Bool", &format!("(and {} {condition})", s.path));
    }
    fn scoped(&self, term: String) -> String {
        if let Some(bindings) = &self.quantified {
            format!(
                "(forall ((index Int)) {}{term}{})",
                bindings.concat(),
                ")".repeat(bindings.len())
            )
        } else {
            term
        }
    }
    fn check(&mut self, s: &State, condition: &str, label: &'static str) {
        self.goals.push((self.at, label));
        let claim = self.scoped(format!("(=> {} {condition})", s.path));
        self.query += &format!("(push)\n(assert (not {claim}))\n(check-sat)\n(pop)\n");
    }
    fn index(&mut self, s: &State, e: &Expr, len: usize) -> Parsed<String> {
        let i = self.eval(s, e)?;
        self.check(
            s,
            &format!("(and (<= 0 {i}) (< {i} {len}))"),
            "array index in bounds",
        );
        Ok(i)
    }
    fn eval(&mut self, s: &State, e: &Expr) -> Parsed<String> {
        match e {
            Expr::Number(n) => Ok(n.to_string()),
            Expr::Var(n) => Ok(s.values[n].clone()),
            Expr::Offset(i, name) => {
                let (start, len) = &s.slices[name];
                let i = self.eval(s, i)?;
                self.check(
                    s,
                    &format!("(and (<= 0 {i}) (< {i} {len}))"),
                    "slice index in bounds",
                );
                Ok(format!("(+ {start} {i})"))
            }
            Expr::Index(n, i, len) => {
                let i = self.index(s, i, *len)?;
                Ok(format!("(select {} {i})", s.values[n]))
            }
            Expr::Call(op, index, _) if op == "arg" => {
                let Expr::Number(i) = **index else {
                    return Err(diagnostic(
                        self.at,
                        "verified arguments need a literal index",
                    ));
                };
                if i == 0 || i >= i32::MAX as u64 {
                    return Err(diagnostic(
                        self.at,
                        "expected a positive command argument index below INT_MAX",
                    ));
                }
                if self.args.insert(i) {
                    self.query += &format!(
                        "(declare-const arg{i} Int)\n(assert (and (<= 0 arg{i}) (<= arg{i} {MAX})))\n"
                    );
                }
                Ok(format!("arg{i}"))
            }
            Expr::BufferIndex(..)
            | Expr::ListField(..)
            | Expr::BufferSize(..)
            | Expr::Call(..)
            | Expr::Length
            | Expr::Transfer(..)
            | Expr::Json(..) => Err(diagnostic(
                self.at,
                "only numeric arguments are supported in verified programs",
            )),
            Expr::Binary(op, l, r) => {
                let a = self.eval(s, l)?;
                if op == "wrapping_add" {
                    let b = self.eval(s, r)?;
                    return Ok(self.bind("Int", &format!("(mod (+ {a} {b}) 18446744073709551616)")));
                }
                if matches!(op.as_str(), "&&" | "||") {
                    let mut right = s.clone();
                    let guard = if op == "&&" {
                        format!("(distinct {a} 0)")
                    } else {
                        format!("(= {a} 0)")
                    };
                    self.assume(&mut right, &guard);
                    let b = self.eval(&right, r)?;
                    let join = if op == "&&" { "and" } else { "or" };
                    return Ok(self.bind(
                        "Int",
                        &format!("(ite ({join} (distinct {a} 0) (distinct {b} 0)) 1 0)"),
                    ));
                }
                let smt = match op.as_str() {
                    "==" => "=",
                    "!=" => "distinct",
                    "/" => "div",
                    "%" => "mod",
                    other => other,
                };
                let b = self.eval(s, r)?;
                let term = format!("({smt} {a} {b})");
                match smt {
                    "+" | "-" | "*" => {
                        let v = self.bind("Int", &term);
                        self.check(
                            s,
                            &format!("(and (<= 0 {v}) (<= {v} {MAX}))"),
                            "arithmetic stays in u64 range",
                        );
                        Ok(v)
                    }
                    "div" | "mod" => {
                        self.check(s, &format!("(> {b} 0)"), "nonzero divisor");
                        Ok(self.bind("Int", &term))
                    }
                    _ => Ok(self.bind("Int", &format!("(ite {term} 1 0)"))),
                }
            }
        }
    }
    fn invariant(
        &mut self,
        s: &mut State,
        clauses: &[Invariant],
        goal: Option<&'static str>,
    ) -> Parsed<()> {
        let at = self.at;
        for clause in clauses {
            self.at = clause.at;
            let holds = if let Some((name, limit)) = &clause.range {
                let upper = self.eval(s, limit)?;
                let range = format!("(and (<= 0 index) (< index {upper}))");
                let mut bound = s.clone();
                bound.values.insert(name.clone(), "index".into());
                self.quantified = Some(Vec::new());
                self.assume(&mut bound, &range);
                let value = self.eval(&bound, &clause.condition)?;
                let term = self.scoped(format!("(=> {range} (distinct {value} 0))"));
                self.quantified = None;
                term
            } else {
                let value = self.eval(s, &clause.condition)?;
                format!("(distinct {value} 0)")
            };
            if let Some(label) = goal {
                self.check(s, &holds, label)
            }
            self.assume(s, &holds);
        }
        self.at = at;
        Ok(())
    }
    fn repeat(
        &mut self,
        s: &mut State,
        guard: &Expr,
        inv: &[Invariant],
        rank: &Expr,
        body: &Block,
    ) -> Parsed<()> {
        self.loops += 1;
        let at = self.at;
        self.invariant(s, inv, Some("loop invariant on entry"))?;
        let mut modified = BTreeSet::new();
        writes(body, &mut modified);
        for name in modified {
            if !s.values.contains_key(&name) {
                continue;
            }
            let v = self.fresh(s.sort(&name));
            if let Some((len, max)) = s.arrays.get(&name) {
                self.query += &format!(
                    "(assert (forall ((i Int)) (=> (and (<= 0 i) (< i {len})) (and (<= 0 (select {v} i)) (<= (select {v} i) {max})))))\n"
                );
            } else {
                self.query += &format!("(assert (and (<= 0 {v}) (<= {v} {MAX})))\n");
            }
            s.values.insert(name, v);
        }
        self.invariant(s, inv, None)?;
        let cond = self.eval(s, guard)?;
        let mut iteration = s.clone();
        self.assume(&mut iteration, &format!("(distinct {cond} 0)"));
        let before = self.eval(&iteration, rank)?;
        self.block(&mut iteration, body)?;
        self.at = at;
        self.invariant(
            &mut iteration,
            inv,
            Some("loop invariant after an iteration"),
        )?;
        let after = self.eval(&iteration, rank)?;
        self.check(
            &iteration,
            &format!("(and (<= 0 {after}) (< {after} {before}))"),
            "strict decrease of the loop measure",
        );
        self.assume(s, &format!("(= {cond} 0)"));
        Ok(())
    }
    fn block(&mut self, s: &mut State, block: &Block) -> Parsed<()> {
        let mut locals = Vec::new();
        for (at, step) in &block.steps {
            self.at = *at;
            match step {
                Step::Call(id) => {
                    self.pending_helpers.insert(*id);
                }
                Step::Return => self.assume(s, "false"),
                Step::Init(n, e) => {
                    let value = self.eval(s, e)?;
                    locals.push(n);
                    s.values.insert(n.clone(), value);
                }
                Step::Slice(slice, body) => {
                    let start = self.eval(s, &slice.start)?;
                    let count = self.eval(s, &slice.count)?;
                    let parent = slice.parent.as_ref().map(|p| &s.slices[p]);
                    if parent.is_some()
                        || !matches!(
                            (&slice.start, &slice.count),
                            (Expr::Number(_), Expr::Number(_))
                        )
                    {
                        let limit =
                            parent.map_or_else(|| slice.capacity.to_string(), |(_, n)| n.clone());
                        self.check(
                            s,
                            &format!(
                                "(and (<= 0 {start}) (> {count} 0) (<= (+ {start} {count}) {limit}))"
                            ),
                            "nonempty slice inside buffer",
                        );
                    }
                    let start = match parent {
                        Some((base, _)) => format!("(+ {base} {start})"),
                        None => start,
                    };
                    let end = format!("(+ {start} {count})");
                    for other in &slice.disjoint {
                        let (a, n) = &s.slices[other];
                        self.check(
                            s,
                            &format!("(or (<= {end} {a}) (<= (+ {a} {n}) {start}))"),
                            "disjoint slices",
                        );
                    }
                    s.slices.insert(slice.name.clone(), (start, count));
                    self.block(s, body)?;
                    s.slices.remove(&slice.name);
                }
                Step::Array(n, len, byte) => {
                    locals.push(n);
                    s.arrays
                        .insert(n.clone(), (*len, if *byte { 255 } else { MAX }));
                    s.values
                        .insert(n.clone(), format!("((as const {ARRAY}) 0)"));
                }
                Step::Assign(dst, e, byte) => {
                    let value = self.eval(s, e)?;
                    if *byte {
                        self.check(
                            s,
                            &format!("(and (<= 0 {value}) (< {value} 256))"),
                            "byte value in range",
                        );
                    }
                    match dst {
                        Expr::Var(n) => {
                            s.values.insert(n.clone(), value);
                        }
                        Expr::Index(n, i, len) => {
                            let i = self.index(s, i, *len)?;
                            let updated =
                                self.bind(ARRAY, &format!("(store {} {i} {value})", s.values[n]));
                            s.values.insert(n.clone(), updated);
                        }
                        _ => unreachable!(),
                    }
                }
                Step::Assert(e) => {
                    let value = self.eval(s, e)?;
                    let holds = format!("(distinct {value} 0)");
                    self.check(s, &holds, "assertion");
                    self.assume(s, &holds);
                }
                Step::Output(e, _) => {
                    self.eval(s, e)?;
                }
                Step::EmitByte(e) => {
                    let value = self.eval(s, e)?;
                    self.check(
                        s,
                        &format!("(and (<= 0 {value}) (< {value} 256))"),
                        "byte value in range",
                    );
                }
                Step::Text(..) => (),
                Step::Select => {
                    return Err(diagnostic(
                        *at,
                        "slice selection and reassignment are outside the verified numeric subset",
                    ));
                }
                Step::Buffer => {
                    return Err(diagnostic(
                        *at,
                        "dynamic buffer allocation is outside the verified numeric subset",
                    ));
                }
                Step::Task => {
                    return Err(diagnostic(
                        *at,
                        "task scopes are outside the verified numeric subset",
                    ));
                }
                Step::Stream => {
                    return Err(diagnostic(
                        *at,
                        "stream transfers are outside the verified numeric subset",
                    ));
                }
                Step::Clock => {
                    return Err(diagnostic(
                        *at,
                        "clock readings are outside the verified numeric subset",
                    ));
                }
                Step::FileOutput => {
                    return Err(diagnostic(
                        *at,
                        "file output is outside the verified numeric subset",
                    ));
                }
                Step::File | Step::Lines(..) => {
                    return Err(diagnostic(
                        *at,
                        "file input is outside the verified numeric subset",
                    ));
                }
                Step::If(e, yes, no) => {
                    let v = self.eval(s, e)?;
                    let cond = format!("(distinct {v} 0)");
                    let mut left = s.clone();
                    self.assume(&mut left, &cond);
                    self.block(&mut left, yes)?;
                    self.assume(s, &format!("(not {cond})"));
                    if let Some(no) = no {
                        self.block(s, no)?
                    }
                    for (n, a) in left.values {
                        let b = &s.values[&n];
                        if &a != b {
                            let joined = self.bind(s.sort(&n), &format!("(ite {cond} {a} {b})"));
                            s.values.insert(n, joined);
                        }
                    }
                    s.path = self.bind("Bool", &format!("(or {} {})", left.path, s.path));
                }
                Step::Loop(cond, inv, Some(rank), body) if !inv.is_empty() => {
                    self.repeat(s, cond, inv, rank, body)?
                }
                Step::Loop(..) => {
                    return Err(diagnostic(
                        *at,
                        "verified loops require `invariant CONDITION; decreases MEASURE;` before the body",
                    ));
                }
            }
        }
        for name in locals {
            s.values.remove(name);
            s.arrays.remove(name);
        }
        Ok(())
    }
}
