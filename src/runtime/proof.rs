use super::{Block, Diagnostic, Expr, Invariant, Parsed, Slice, Step};
use crate::{baseline, symbolic};
use std::collections::{BTreeMap, BTreeSet};

const ARRAY: &str = "(Array Int Int)";
const MAX: u64 = u64::MAX;

#[derive(Clone)]
struct State {
    path: String,
    values: BTreeMap<String, String>,
    arrays: BTreeMap<String, (usize, u64)>,
    slices: BTreeMap<String, View>,
}

#[derive(Clone)]
struct View {
    start: String,
    count: String,
    owners: BTreeMap<String, String>,
    ancestors: BTreeMap<String, String>,
}

impl View {
    fn roots<'a>(&'a self, s: &State) -> impl Iterator<Item = (&'a String, &'a String)> {
        self.ancestors
            .iter()
            .filter(|(name, _)| s.arrays.contains_key(*name))
    }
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
    args: BTreeMap<u64, usize>,
    goals: Vec<Goal>,
    in_helper: bool,
    at: usize,
    loops: usize,
}

struct Goal {
    span: std::ops::Range<usize>,
    label: &'static str,
    replay: Option<usize>,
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
    p.in_helper = true;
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
    for Goal {
        span,
        label,
        replay,
    } in &p.goals
    {
        let failure = |msg: &str| Diagnostic::new("runtime-proof", msg, span.start, span.end);
        match answers.next() {
            Some("unsat") => (),
            Some("sat") => {
                let detail = replay
                    .and_then(|end| p.witness(end))
                    .unwrap_or_else(|| "check the code and loop invariants".into());
                return Err(failure(&format!("cannot prove {label}; {detail}")));
            }
            Some("unknown") => {
                return Err(failure(&format!("solver inconclusive for {label}")));
            }
            _ => return Err(failure("invalid or incomplete solver response")),
        }
    }
    if answers.next().is_some() {
        return Err(diagnostic(0, "unexpected solver output"));
    }
    let mut report = serde_json::json!({"status":"passed","loops":p.loops,"obligations":p.goals.len(),
        "u64_arguments":p.args.keys().collect::<Vec<_>>(),"query_sha256":baseline::hash(&p.query),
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
            Step::Assign(Expr::Var(n) | Expr::Index(n, ..) | Expr::BufferIndex(n, ..), ..) => {
                names.insert(n.clone());
            }
            Step::Loop(_, _, _, body) => writes(body, names),
            Step::Slice(slice, body) => {
                writes(body, names);
                if names.remove(&slice.name) {
                    names.insert(slice.owner.clone());
                    if let Some((_, other)) = &slice.choice {
                        names.insert(other.owner.clone());
                    }
                }
            }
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
    fn witness(&self, end: usize) -> Option<String> {
        let args = self
            .args
            .iter()
            .filter_map(|(&i, &at)| (at < end).then_some(i))
            .collect::<Vec<_>>();
        let names = args.iter().map(|i| format!("arg{i}")).collect::<Vec<_>>();
        let mut query = self.query[..end].replace("(check-sat)\n", "");
        query += &format!("(check-sat)\n(get-value ({}))\n", names.join(" "));
        let model = symbolic::process(&symbolic::solver_path(), &["-in", "-smt2"], &query).ok()?;
        let mut fields = model
            .split(['(', ')', ' ', '\n', '\r', '\t'])
            .filter(|s| !s.is_empty());
        if fields.next()? != "sat" {
            return None;
        }
        let mut detail = "replay with".to_owned();
        for (i, name) in args.into_iter().zip(names) {
            if fields.next()? != name {
                return None;
            }
            let value = fields.next()?.parse::<u64>().ok()?;
            detail += &format!(" arg({i})={value}");
        }
        fields.next().is_none().then_some(detail)
    }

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
        self.goal(s, condition, label, false, self.at..self.at + 1);
    }
    fn check_slice(
        &mut self,
        s: &State,
        condition: &str,
        label: &'static str,
        span: std::ops::Range<usize>,
    ) {
        let replay = !self.in_helper && self.loops == 0 && !self.args.is_empty();
        self.goal(s, condition, label, replay, span);
    }
    fn goal(
        &mut self,
        s: &State,
        condition: &str,
        label: &'static str,
        replay: bool,
        span: std::ops::Range<usize>,
    ) {
        let claim = self.scoped(format!("(=> {} {condition})", s.path));
        self.query += &format!("(push)\n(assert (not {claim}))\n");
        self.goals.push(Goal {
            span,
            label,
            replay: replay.then_some(self.query.len()),
        });
        self.query += "(check-sat)\n(pop)\n";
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
            Expr::Offset(i, _, site) if !matches!(site.bound, super::IndexBound::Slice) => {
                self.eval(s, i)
            }
            Expr::Offset(i, name, site) => {
                let View {
                    start, count: len, ..
                } = &s.slices[name];
                let i = self.eval(s, i)?;
                self.check_slice(
                    s,
                    &format!("(and (<= 0 {i}) (< {i} {len}))"),
                    "slice index in bounds",
                    site.span.clone(),
                );
                Ok(format!("(+ {start} {i})"))
            }
            Expr::Index(n, i, len) => {
                let i = self.index(s, i, *len)?;
                Ok(format!("(select {} {i})", s.values[n]))
            }
            Expr::Arg(index, span) => {
                let invalid =
                    |message| Diagnostic::new("runtime-proof", message, span.start, span.end);
                let Expr::Number(i) = **index else {
                    return Err(invalid("verified arguments need a literal index"));
                };
                if i == 0 || i >= i32::MAX as u64 {
                    return Err(invalid(
                        "expected a positive command argument index below INT_MAX",
                    ));
                }
                if let std::collections::btree_map::Entry::Vacant(entry) = self.args.entry(i) {
                    entry.insert(self.query.len());
                    self.query += &format!(
                        "(declare-const arg{i} Int)\n(assert (and (<= 0 arg{i}) (<= arg{i} {MAX})))\n"
                    );
                }
                Ok(format!("arg{i}"))
            }
            Expr::BufferIndex(name, index) if s.slices.contains_key(name) => {
                let i = self.eval(s, index)?;
                let mut value = "0".to_owned();
                for (root, guard) in s.slices[name].roots(s) {
                    value = self.bind(
                        "Int",
                        &format!("(ite {guard} (select {} {i}) {value})", s.values[root]),
                    );
                }
                Ok(value)
            }
            Expr::BufferIndex(..)
            | Expr::ListField(..)
            | Expr::BufferSize(..)
            | Expr::Refusal(_)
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
        for (name, view) in &s.slices {
            if modified.remove(name) {
                modified.extend(view.roots(s).map(|(root, _)| root.clone()));
            }
        }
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
    fn range(&mut self, s: &State, slice: &Slice) -> Parsed<View> {
        self.at = slice.at;
        let start = self.eval(s, &slice.start)?;
        let count = self.eval(s, &slice.count)?;
        let parent = s.slices.get(&slice.owner);
        if parent.is_some()
            || !matches!(
                (&slice.start, &slice.count),
                (Expr::Number(_), Expr::Number(_))
            )
        {
            let limit = parent.map_or_else(|| slice.capacity.to_string(), |p| p.count.clone());
            self.check_slice(
                s,
                &format!("(and (<= 0 {start}) (> {count} 0) (<= (+ {start} {count}) {limit}))"),
                "nonempty slice inside buffer",
                slice.at..slice.at + 1,
            );
        }
        let start = match parent {
            Some(p) => self.bind("Int", &format!("(+ {} {start})", p.start)),
            None => start,
        };
        for (other, reader, _) in &slice.disjoint {
            let active = &s.slices[other];
            let Some(same) = active.owners.get(&slice.owner) else {
                continue;
            };
            let Some(live) = s.slices[reader].ancestors.get(other) else {
                continue;
            };
            let View {
                start: a, count: n, ..
            } = active;
            let apart = format!("(or (<= (+ {start} {count}) {a}) (<= (+ {a} {n}) {start}))");
            self.check_slice(
                s,
                &format!("(=> (and {same} {live}) {apart})"),
                "disjoint slices",
                slice.at..slice.at + 1,
            );
        }
        let owners = BTreeMap::from([(slice.owner.clone(), "true".into())]);
        let mut ancestors = owners.clone();
        ancestors.insert(slice.name.clone(), "true".into());
        if let Some(p) = parent {
            ancestors.extend(p.ancestors.clone());
        }
        Ok(View {
            start,
            count,
            owners,
            ancestors,
        })
    }

    fn select(&mut self, s: &State, slice: &Slice) -> Parsed<View> {
        let Some((guard, alternative)) = &slice.choice else {
            return self.range(s, slice);
        };
        let flag = self.eval(s, guard)?;
        let cond = format!("(distinct {flag} 0)");
        let mut left = s.clone();
        let mut right = s.clone();
        self.assume(&mut left, &cond);
        self.assume(&mut right, &format!("(not {cond})"));
        let mut yes = self.range(&left, slice)?;
        let no = self.range(&right, alternative)?;
        yes.start = self.bind("Int", &format!("(ite {cond} {} {})", yes.start, no.start));
        yes.count = self.bind("Int", &format!("(ite {cond} {} {})", yes.count, no.count));
        for (a, b) in [
            (&mut yes.owners, no.owners),
            (&mut yes.ancestors, no.ancestors),
        ] {
            for name in b.keys() {
                a.entry(name.clone()).or_insert_with(|| "false".into());
            }
            for (name, selected) in a {
                let other = b.get(name).map_or("false", String::as_str);
                if selected != other {
                    *selected = self.bind("Bool", &format!("(ite {cond} {selected} {other})"));
                }
            }
        }
        Ok(yes)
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
                    let view = self.select(s, slice)?;
                    s.slices.insert(slice.name.clone(), view);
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
                        Expr::BufferIndex(name, index) if s.slices.contains_key(name) => {
                            let i = self.eval(s, index)?;
                            let roots: Vec<_> = s.slices[name].roots(s).collect();
                            for (root, guard) in roots {
                                let old = &s.values[root];
                                let updated = self.bind(
                                    ARRAY,
                                    &format!("(ite {guard} (store {old} {i} {value}) {old})"),
                                );
                                s.values.insert(root.clone(), updated);
                            }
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
                Step::ReassignSlice => {
                    return Err(diagnostic(
                        *at,
                        "slice reassignment is outside the verified numeric subset",
                    ));
                }
                Step::Buffer | Step::Storage(_) => {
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
