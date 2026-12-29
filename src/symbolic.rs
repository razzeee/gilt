//! Source-level SMT verification. Z3 and this translation are trusted, not a proof kernel.
use crate::{
    Diagnostic, Report, baseline,
    engine::{self, Env, Value},
    profile,
    syntax::{Expr, Function, Kind, Program, Type},
};
use num_bigint::BigInt;
use num_traits::Zero;
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fmt::Write as _,
    fs,
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use wait_timeout::ChildExt;

const MAX_NODES: usize = 50_000;
const MAX_OUTPUT: u64 = 4_194_304;

mod composite;
pub mod induction;
pub mod obligation;
pub mod quality;
mod strings;

#[cfg(test)]
mod tests;

#[derive(Clone, Debug)]
struct Term {
    value: String,
    safe: String,
}

#[derive(Clone)]
struct Encoder<'a> {
    program: &'a Program,
    induction: Option<&'a str>,
    definitions: Vec<String>,
    result_sort: Option<&'static str>,
    nodes: usize,
    mode: ProofMode,
    assumptions: Vec<String>,
    callees: BTreeSet<String>,
    strings: strings::Labels,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ProofMode {
    Inline,
    Modular,
}

fn and(terms: impl IntoIterator<Item = String>) -> String {
    let terms: Vec<_> = terms.into_iter().collect();
    match terms.len() {
        0 => "true".into(),
        1 => terms[0].clone(),
        _ => format!("(and {})", terms.join(" ")),
    }
}

fn numeral(n: &BigInt) -> String {
    if n.sign() == num_bigint::Sign::Minus {
        format!("(- {})", n.magnitude())
    } else {
        n.to_string()
    }
}

fn case_size(payload: Option<Type>) -> BigInt {
    match payload {
        None => 1.into(),
        Some(Type::Bool) => 2.into(),
        Some(t) => t.maximum().unwrap() - t.minimum() + 1,
    }
}

fn range(value: &str, ty: Type) -> String {
    if let Some([(_, a), (_, b)]) = ty.cases() {
        return format!(
            "(and (<= 0 {value}) (< {value} {}))",
            case_size(a) + case_size(b)
        );
    }
    ty.maximum().map_or_else(
        || "true".into(),
        |max| {
            format!(
                "(and (<= {} {value}) (<= {value} {max}))",
                numeral(&ty.minimum())
            )
        },
    )
}

fn sort(ty: Type) -> &'static str {
    match ty {
        Type::Bool => "Bool",
        Type::F32 => "(_ FloatingPoint 8 24)",
        Type::F64 => "(_ FloatingPoint 11 53)",
        _ => "Int",
    }
}

impl Encoder<'_> {
    fn guard_assumptions<'a>(
        &mut self,
        start: usize,
        conditions: impl IntoIterator<Item = &'a String>,
    ) {
        if start < self.assumptions.len() {
            let guard = and(conditions.into_iter().filter(|s| *s != "true").cloned());
            if guard == "true" {
                return;
            }
            let facts = and(self.assumptions.drain(start..));
            self.assumptions.push(format!("(=> {guard} {facts})"));
        }
    }

    fn bind(&mut self, value: String, ty: Type) -> String {
        let name = format!("v{}", self.definitions.len());
        let ty = sort(ty);
        if let Some(sort) = self.result_sort {
            self.definitions
                .push(format!("(define-fun {name} ((r {sort})) {ty} {value})"));
            return format!("({name} r)");
        }
        self.definitions
            .push(format!("(define-fun {name} () {ty} {value})"));
        name
    }

    fn term(
        &mut self,
        expr: &Expr,
        env: &BTreeMap<String, String>,
        spec: bool,
    ) -> Result<Term, String> {
        self.nodes += 1;
        if self.nodes > MAX_NODES {
            return Err(format!(
                "symbolic expansion exceeds {MAX_NODES} expression nodes"
            ));
        }
        let result = match &expr.kind {
            Kind::Record(record) => self.record(record, env, spec)?,
            Kind::String(text) => return self.literal(text),
            Kind::Decimal(_, bits) => Term {
                value: match expr.ty {
                    Some(Type::F32) => format!("((_ to_fp 8 24) #x{bits:08x})"),
                    Some(Type::F64) => format!("((_ to_fp 11 53) #x{bits:016x})"),
                    _ => return Err("unresolved decimal precision".into()),
                },
                safe: "true".into(),
            },
            Kind::Slice(input, start, count) => {
                let input = self.term(input, env, spec)?;
                let start = self.term(start, env, spec)?;
                let count = self.term(count, env, spec)?;
                return self.slice(input, start, count);
            }
            Kind::Field(input, field) if input.ty.is_some_and(Type::is_float) => {
                let Term { value, safe } = self.term(input, env, spec)?;
                let value = match field.name.as_str() {
                    "is_finite" => format!("(not (or (fp.isInfinite {value}) (fp.isNaN {value})))"),
                    "is_infinite" => format!("(fp.isInfinite {value})"),
                    "is_nan" => format!("(fp.isNaN {value})"),
                    _ => return Err("unsupported floating-point classification".into()),
                };
                Term { value, safe }
            }
            Kind::Field(input, field) if input.ty == Some(Type::String) => {
                let mut term = self.term(input, env, spec)?;
                let bytes = self.bytes(&term.value)?;
                if field.name == "utf8_bytes" {
                    term.value = bytes;
                }
                term
            }
            Kind::Field(input, field) => {
                let mut term = self.term(input, env, spec)?;
                let Type::Record(id) = input.ty.unwrap() else {
                    unreachable!()
                };
                term.value = self.field(id, &term.value, &field.name)?;
                term
            }
            Kind::Construct(case, payload) => {
                self.construct(expr.ty.unwrap(), case, payload.as_deref(), env, spec)?
            }
            Kind::Match(input, arms) => self.match_arms(input, arms, env, spec)?,
            Kind::Number(n) => Term {
                value: numeral(n),
                safe: "true".into(),
            },
            Kind::Bool(b) => Term {
                value: b.to_string(),
                safe: "true".into(),
            },
            Kind::Name(name) => Term {
                value: env.get(name).ok_or("unbound symbolic variable")?.clone(),
                safe: "true".into(),
            },
            Kind::Not(e) => {
                let e = self.term(e, env, spec)?;
                Term {
                    value: format!("(not {})", e.value),
                    safe: e.safe,
                }
            }
            Kind::Convert(destination @ (Type::I8 | Type::U8), _, inner)
                if !spec && inner.ty.is_some_and(Type::is_float) =>
            {
                let precision = if inner.ty == Some(Type::F32) {
                    "8 24"
                } else {
                    "11 53"
                };
                let Term { value: x, safe } = self.term(inner, env, spec)?;
                let (lower, upper) = if *destination == Type::I8 {
                    (129, 128)
                } else {
                    (1, 256)
                };
                let bounds = format!(
                    "(and (fp.gt {x} ((_ to_fp {precision}) RNE (- {lower}.0))) (fp.lt {x} ((_ to_fp {precision}) RNE {upper}.0)))"
                );
                let magnitude = self.bind(
                    format!("(bv2int ((_ fp.to_ubv 8) RTZ (fp.abs {x})))"),
                    *destination,
                );
                Term {
                    safe: and([safe, bounds]),
                    value: format!("(ite (fp.isNegative {x}) (- {magnitude}) {magnitude})"),
                }
            }
            Kind::Convert(destination, _, inner) => {
                if destination.is_float() || inner.ty.is_some_and(Type::is_float) {
                    return Err("unsupported floating-point conversion".into());
                }
                let inner = self.term(inner, env, spec)?;
                Term {
                    safe: and([inner.safe, range(&inner.value, *destination)]),
                    value: inner.value,
                }
            }
            Kind::Neg(inner) if expr.ty.is_some_and(Type::is_float) => {
                let inner = self.term(inner, env, spec)?;
                Term {
                    value: format!("(fp.neg {})", inner.value),
                    safe: inner.safe,
                }
            }
            Kind::Neg(inner) => {
                let inner = self.term(inner, env, spec)?;
                let value = format!("(- {})", inner.value);
                let safe = if spec {
                    inner.safe
                } else {
                    and([inner.safe, range(&value, expr.ty.unwrap())])
                };
                Term { value, safe }
            }
            Kind::If(c, a, b) => {
                let c = self.term(c, env, spec)?;
                let a = self.term(a, env, spec)?;
                let b = self.term(b, env, spec)?;
                if expr.ty == Some(Type::String) {
                    return self.choice(c, a, b);
                }
                Term {
                    value: format!("(ite {} {} {})", c.value, a.value, b.value),
                    safe: and([c.safe, format!("(ite {} {} {})", c.value, a.safe, b.safe)]),
                }
            }
            Kind::Binary(op, a, b) if a.ty.is_some_and(Type::is_float) => {
                let a = self.term(a, env, spec)?;
                let b = self.term(b, env, spec)?;
                let operation = match op.as_str() {
                    "+" => "fp.add RNE",
                    "-" => "fp.sub RNE",
                    "*" => "fp.mul RNE",
                    "/" => "fp.div RNE",
                    "==" | "!=" => "fp.eq",
                    "<" => "fp.lt",
                    "<=" => "fp.leq",
                    ">" => "fp.gt",
                    ">=" => "fp.geq",
                    _ => return Err(format!("unsupported floating-point operator `{op}`")),
                };
                let mut value = format!("({operation} {} {})", a.value, b.value);
                if op == "!=" {
                    value = format!("(not {value})");
                }
                Term {
                    value,
                    safe: and([a.safe, b.safe]),
                }
            }
            Kind::Binary(op, a, b) => {
                if a.ty == Some(Type::String) && op != "+" {
                    return Err(strings::CONTENT.into());
                }
                let a = self.term(a, env, spec)?;
                let b = self.term(b, env, spec)?;
                if expr.ty == Some(Type::String) {
                    return self.join(a, b);
                }
                let mut safe = vec![a.safe.clone()];
                safe.push(match op.as_str() {
                    "&&" => format!("(=> {} {})", a.value, b.safe),
                    "||" => format!("(=> (not {}) {})", a.value, b.safe),
                    _ => b.safe.clone(),
                });
                let value = match op.as_str() {
                    "&&" => format!("(and {} {})", a.value, b.value),
                    "||" => format!("(or {} {})", a.value, b.value),
                    "==" => format!("(= {} {})", a.value, b.value),
                    "!=" => format!("(not (= {} {}))", a.value, b.value),
                    "/" | "%" => {
                        safe.push(format!("(not (= {} 0))", b.value));
                        // SMT integer division is not truncation toward zero for negatives.
                        let abs_a = format!("(ite (>= {0} 0) {0} (- {0}))", a.value);
                        let abs_b = format!("(ite (>= {0} 0) {0} (- {0}))", b.value);
                        let quotient = self.bind(format!("(div {abs_a} {abs_b})"), Type::Int);
                        let truncated = self.bind(
                            format!(
                                "(ite (= (>= {} 0) (>= {} 0)) {quotient} (- {quotient}))",
                                a.value, b.value
                            ),
                            Type::Int,
                        );
                        if op == "/" {
                            truncated
                        } else {
                            format!("(- {} (* {} {truncated}))", a.value, b.value)
                        }
                    }
                    _ => format!("({op} {} {})", a.value, b.value),
                };
                let value = self.bind(value, expr.ty.unwrap());
                if !spec && ["+", "-", "*", "/", "%"].contains(&op.as_str()) {
                    safe.push(range(&value, expr.ty.unwrap()));
                }
                Term {
                    value,
                    safe: and(safe),
                }
            }
            Kind::Call(name, args) => {
                let function = self
                    .program
                    .functions
                    .iter()
                    .find(|f| f.name == *name)
                    .unwrap();
                let mut arguments = BTreeMap::new();
                let mut safety = Vec::new();
                for (arg, (name, ty)) in args.iter().zip(&function.params) {
                    let arg = self.term(arg, env, spec)?;
                    safety.extend([arg.safe, self.bounds(&arg.value, *ty)?]);
                    arguments.insert(name.clone(), arg.value);
                }
                let pre_start = self.assumptions.len();
                let pre = self.contracts(&function.requires, &arguments)?;
                self.guard_assumptions(pre_start, &safety);
                safety.extend([pre.safe, pre.value]);
                if self.induction == Some(name.as_str()) {
                    let rank = function.decreases.as_ref().unwrap();
                    safety.push(format!("(< {} {})", arguments[rank], env[rank]));
                }
                let call_start = self.assumptions.len();
                if self.mode == ProofMode::Modular || function.decreases.is_some() {
                    self.callees.insert(name.clone());
                    // A deterministic abstract function, constrained only by its verified contract.
                    // All assumptions are guarded by argument validity and the call precondition.
                    let names = function
                        .params
                        .iter()
                        .map(|(n, _)| arguments[n].clone())
                        .collect::<Vec<_>>();
                    let symbol = format!("callee_{}", function.name);
                    let application = if names.is_empty() {
                        symbol
                    } else {
                        format!("({symbol} {})", names.join(" "))
                    };
                    let value = if function.returns == Type::String
                        || function.params.iter().any(|(_, ty)| *ty == Type::String)
                    {
                        self.abstract_result(function.returns)
                    } else {
                        self.bind(application, function.returns)
                    };
                    let guard = self.bind(and(safety), Type::Bool);
                    arguments.insert("result".into(), value.clone());
                    let post = self.contracts(&function.ensures, &arguments)?;
                    self.assumptions.push(and([
                        self.bounds(&value, function.returns)?,
                        post.safe,
                        post.value,
                    ]));
                    self.guard_assumptions(call_start, [&guard]);
                    Term { value, safe: guard }
                } else {
                    let body = self.term(&function.body, &arguments, false)?;
                    arguments.insert("result".into(), body.value.clone());
                    let post_start = self.assumptions.len();
                    let post = self.contracts(&function.ensures, &arguments)?;
                    self.guard_assumptions(post_start, [&body.safe]);
                    self.guard_assumptions(call_start, &safety);
                    safety.extend([body.safe, post.safe, post.value]);
                    Term {
                        value: body.value,
                        safe: and(safety),
                    }
                }
            }
        };
        if expr.ty == Some(Type::String) {
            self.bytes(&result.value)?;
            return Ok(result);
        }
        Ok(Term {
            value: self.bind(result.value, expr.ty.unwrap()),
            safe: self.bind(result.safe, Type::Bool),
        })
    }

    fn contracts(
        &mut self,
        clauses: &[Expr],
        env: &BTreeMap<String, String>,
    ) -> Result<Term, String> {
        let mut result = Term {
            value: "true".into(),
            safe: "true".into(),
        };
        for clause in clauses {
            let start = self.assumptions.len();
            let next = self.term(clause, env, true)?;
            self.guard_assumptions(start, [&result.safe, &result.value]);
            result.safe = self.bind(
                and([result.safe, format!("(=> {} {})", result.value, next.safe)]),
                Type::Bool,
            );
            result.value = self.bind(and([result.value, next.value]), Type::Bool);
        }
        Ok(result)
    }
}

#[derive(Debug, Serialize)]
pub struct FunctionProof {
    pub name: String,
    pub status: &'static str,
    pub non_vacuity: String,
    pub counterexample_query: String,
    pub counterexample_replayed: bool,
    pub dependencies: Vec<String>,
    pub concrete_counterexample_query: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ProofReport {
    pub schema_version: u32,
    pub semantics: &'static str,
    pub source_sha256: String,
    pub baseline_sha256: Option<String>,
    pub solver: String,
    pub status: &'static str,
    pub functions: Vec<FunctionProof>,
    pub diagnostics: Vec<Diagnostic>,
    pub tests_passed: usize,
    pub query_sha256: BTreeMap<String, String>,
    pub trust: Vec<&'static str>,
    pub solver_queries: usize,
    pub cache_hits: usize,
    pub elapsed_ms: f64,
    pub proof_mode: ProofMode,
}

impl ProofReport {
    fn new(source_sha256: String, protected: Option<&str>, mode: ProofMode) -> Self {
        Self {
            schema_version: 1,
            semantics: baseline::SEMANTICS,
            source_sha256,
            baseline_sha256: protected.map(baseline::hash),
            solver: String::new(),
            status: "passed",
            functions: Vec::new(),
            diagnostics: Vec::new(),
            tests_passed: 0,
            query_sha256: BTreeMap::new(),
            trust: vec![
                "parser, type checker, interpreter, and SMT translation",
                "Z3's satisfiability/unsatisfiability answers (no independent proof kernel)",
                "Rust compiler, dependencies, host execution environment",
                "baseline provenance and enforcement supplied by the caller",
            ],
            solver_queries: 0,
            cache_hits: 0,
            elapsed_ms: 0.0,
            proof_mode: mode,
        }
    }

    pub fn source_error(source_sha256: String, mode: ProofMode, diagnostic: Diagnostic) -> Self {
        Self {
            status: "failed",
            diagnostics: vec![diagnostic],
            ..Self::new(source_sha256, None, mode)
        }
    }
}

pub struct ProofRun {
    pub(crate) counterexample_owners: BTreeMap<usize, String>,
    pub report: ProofReport,
    pub queries: BTreeMap<String, String>,
}

impl ProofRun {
    fn fail(&mut self, diagnostic: Diagnostic) {
        self.report.status = "failed";
        self.report.diagnostics.push(diagnostic);
    }

    pub fn save(
        &self,
        directory: &Path,
        source: &str,
        baseline: Option<&str>,
    ) -> Result<(), String> {
        if baseline::hash(source) != self.report.source_sha256
            || baseline.map(baseline::hash) != self.report.baseline_sha256
            || self
                .queries
                .iter()
                .map(|(name, query)| (name.clone(), baseline::hash(query)))
                .collect::<BTreeMap<_, _>>()
                != self.report.query_sha256
        {
            return Err("evidence inputs do not match the proof report hashes".into());
        }
        fs::create_dir(directory).map_err(|e| format!("evidence directory must be new: {e}"))?;
        fs::write(directory.join("source.proof"), source).map_err(|e| e.to_string())?;
        if let Some(baseline) = baseline {
            fs::write(directory.join("baseline.json"), baseline).map_err(|e| e.to_string())?;
        }
        for (name, query) in &self.queries {
            fs::write(directory.join(name), query).map_err(|e| e.to_string())?;
        }
        fs::write(
            directory.join("report.json"),
            serde_json::to_vec_pretty(&self.report).unwrap(),
        )
        .map_err(|e| e.to_string())
    }
}

pub fn solver_path() -> String {
    env::var("GILT_Z3")
        .or_else(|_| env::var("PROOF_Z3"))
        .unwrap_or_else(|_| "z3".into())
}

pub(crate) fn process(solver: &str, args: &[&str], input: &str) -> Result<String, String> {
    process_parts(&Solver::new(solver), args, &[input])
}

struct Solver {
    path: String,
    budget: Option<(Arc<AtomicBool>, Instant)>,
}

impl Solver {
    fn new(path: &str) -> Self {
        Self {
            path: path.into(),
            budget: None,
        }
    }

    fn stopped(&self) -> bool {
        self.budget.as_ref().is_some_and(|(cancel, deadline)| {
            cancel.load(Ordering::Relaxed) || Instant::now() >= *deadline
        })
    }

    fn wait(&self, child: &mut std::process::Child) -> bool {
        let timeout = Duration::from_secs(10);
        if self.budget.is_none() {
            return matches!(child.wait_timeout(timeout), Ok(Some(_)));
        }
        let start = Instant::now();
        while !self.stopped() && start.elapsed() < timeout {
            match child.wait_timeout(Duration::from_millis(20)) {
                Ok(Some(_)) => return true,
                Err(_) => break,
                Ok(None) => {}
            }
        }
        false
    }
}

fn process_parts(solver: &Solver, args: &[&str], input: &[&str]) -> Result<String, String> {
    if solver.stopped() {
        return Err("proof cancelled or deadline exceeded".into());
    }
    let spawn = profile::span("proof.spawn");
    let mut command = Command::new(&solver.path);
    #[cfg(any(target_os = "linux", target_vendor = "apple"))]
    if solver.budget.is_some() {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start Z3 `{}`: {e}", solver.path))?;
    drop(spawn);
    profile::count(
        "proof.sent_bytes",
        input.iter().map(|part| part.len()).sum(),
    );
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout
            .take(MAX_OUTPUT + 1)
            .read_to_end(&mut bytes)
            .map(|_| bytes)
    });
    let errors = thread::spawn(move || {
        let mut bytes = Vec::new();
        stderr
            .take(MAX_OUTPUT + 1)
            .read_to_end(&mut bytes)
            .map(|_| bytes)
    });
    let (timed_out, written) = thread::scope(|scope| {
        let writer = scope.spawn(move || {
            input
                .iter()
                .try_for_each(|part| stdin.write_all(part.as_bytes()))
        });
        let timed_out = !solver.wait(&mut child);
        #[cfg(any(target_os = "linux", target_vendor = "apple"))]
        if solver.budget.is_some() {
            use rustix::process::{Pid, Signal, kill_process_group};
            let _ = kill_process_group(Pid::from_child(&child), Signal::KILL);
        }
        if timed_out {
            let _ = child.kill();
        }
        (timed_out, writer.join())
    });
    let status = child.wait().map_err(|e| e.to_string())?;
    let written = written.map_err(|_| "solver writer thread failed")?;
    let stdout = reader
        .join()
        .map_err(|_| "solver reader thread failed")?
        .map_err(|e| e.to_string())?;
    let stderr = errors
        .join()
        .map_err(|_| "solver stderr thread failed")?
        .map_err(|e| e.to_string())?;
    if timed_out {
        return Err("solver wall-clock deadline exceeded; inconclusive".into());
    }
    written.map_err(|e| e.to_string())?;
    if stdout.len() as u64 > MAX_OUTPUT || stderr.len() as u64 > MAX_OUTPUT {
        return Err("solver output limit exceeded".into());
    }
    if !status.success() || !stderr.is_empty() {
        return Err(format!(
            "solver failed: {}",
            String::from_utf8_lossy(&stderr)
        ));
    }
    String::from_utf8(stdout).map_err(|e| e.to_string())
}

fn solve(solver: &Solver, query: &str) -> Result<String, String> {
    let output = process_parts(solver, &["-in", "-smt2"], &[query])?;
    match output.trim() {
        "sat" | "unsat" | "unknown" => Ok(output.trim().into()),
        _ => Err(format!("invalid solver response: {output}")),
    }
}

fn model(
    program: &Program,
    solver: &Solver,
    query: &str,
    params: &[(String, Type)],
) -> Result<(Env, String), String> {
    model_with_labels(program, solver, query, params, &[])
}

fn model_with_labels(
    program: &Program,
    solver: &Solver,
    query: &str,
    params: &[(String, Type)],
    points: &[usize],
) -> Result<(Env, String), String> {
    if params.is_empty() {
        return Ok((Env::new(), query.into()));
    }
    let mut names = Vec::new();
    for (i, (_, ty)) in params.iter().enumerate() {
        names.push(format!("p{i}"));
        if *ty == Type::String {
            names.push(format!("p{i}_bytes"));
            for j in 0..*points.get(i).ok_or("missing string model layout")? {
                names.extend([format!("p{i}_x{j}"), format!("p{i}_y{j}")]);
            }
        }
    }
    let query = format!("{query}(get-value ({}))\n", names.join(" "));
    let output = process_parts(solver, &["-in", "-smt2"], &[&query])?;
    Ok((decode_model(program, &output, params)?, query))
}

fn decode_model(program: &Program, output: &str, params: &[(String, Type)]) -> Result<Env, String> {
    let mut tokens = output
        .split(|c: char| c.is_whitespace() || c == '(' || c == ')')
        .filter(|s| !s.is_empty())
        .peekable();
    if tokens.next() != Some("sat") {
        return Err("invalid counterexample model".into());
    }
    let mut env = Env::new();
    let mut replay_bytes = 1 << 20;
    for (i, (name, ty)) in params.iter().enumerate() {
        if tokens.next().ok_or("missing model variable")? != format!("p{i}") {
            return Err("unexpected model variable".into());
        }
        let raw = tokens.next().ok_or("missing model value")?;
        let value = if *ty == Type::String {
            Value::String(strings::witness(i, raw, &mut tokens, &mut replay_bytes)?)
        } else if ty.is_float() {
            let digits = if *ty == Type::F32 { 8 } else { 16 };
            let hex = raw
                .strip_prefix("#x")
                .filter(|s| s.len() == digits && s.bytes().all(|b| b.is_ascii_hexdigit()))
                .ok_or("invalid floating-point model bits")?;
            if *ty == Type::F32 {
                Value::F32(u32::from_str_radix(hex, 16).map_err(|_| "invalid f32 model bits")?)
            } else {
                Value::F64(u64::from_str_radix(hex, 16).map_err(|_| "invalid f64 model bits")?)
            }
        } else if *ty == Type::Bool {
            Value::Bool(match raw {
                "true" => true,
                "false" => false,
                _ => return Err("invalid model boolean".into()),
            })
        } else {
            let digits = if raw == "-" {
                tokens.next().ok_or("missing model integer")?
            } else {
                raw
            };
            let magnitude = digits
                .parse::<num_bigint::BigUint>()
                .map_err(|_| "invalid model integer")?;
            let value = if raw == "-" {
                -BigInt::from(magnitude)
            } else {
                magnitude.into()
            };
            let index = value - ty.minimum();
            if index < BigInt::zero() || index >= composite::size(program, *ty)? {
                return Err("model input outside declared domain".into());
            }
            engine::domain::value(program, *ty, index)
        };
        env.insert(name.clone(), value);
    }
    if tokens.next().is_some() {
        return Err("invalid counterexample model".into());
    }
    Ok(env)
}

fn queries(
    program: &Program,
    function: &Function,
    mode: ProofMode,
) -> Result<(String, String, usize), String> {
    encode_queries(program, function, mode, &mut Vec::new())
}

fn encode_queries(
    program: &Program,
    function: &Function,
    mode: ProofMode,
    points: &mut Vec<usize>,
) -> Result<(String, String, usize), String> {
    let _encode = profile::span("proof.encode");
    let mut encoder = Encoder {
        program,
        induction: None,
        definitions: Vec::new(),
        result_sort: None,
        nodes: 0,
        mode,
        assumptions: Vec::new(),
        callees: BTreeSet::new(),
        strings: Default::default(),
    };
    let mut env = BTreeMap::new();
    let mut declarations = String::new();
    let mut domains = Vec::new();
    for (i, (name, ty)) in function.params.iter().enumerate() {
        let symbol = format!("p{i}");
        if ty.is_float() {
            let (width, format) = if *ty == Type::F32 {
                (32, "8 24")
            } else {
                (64, "11 53")
            };
            declarations.push_str(&format!("(declare-const {symbol} (_ BitVec {width}))\n"));
            env.insert(name.clone(), format!("((_ to_fp {format}) {symbol})"));
            continue;
        }
        declarations.push_str(&format!("(declare-const {symbol} {})\n", sort(*ty)));
        if *ty == Type::String {
            encoder.label_input(&symbol);
        } else {
            domains.push(encoder.bounds(&symbol, *ty)?);
        }
        env.insert(name.clone(), symbol);
    }
    // Non-vacuity must refer to actual implementations, not existential abstract results.
    // Compile only preconditions here, avoiding expansion of the function's entire body.
    let concrete_reachability = if mode == ProofMode::Modular {
        let mut concrete = encoder.clone();
        concrete.mode = ProofMode::Inline;
        let pre = concrete.contracts(&function.requires, &env)?;
        if !concrete.callees.is_empty() {
            return Err("preconditions cannot depend on a recursive function".into());
        }
        Some(format!(
            "; {}: {} concrete admission\n(set-logic ALL)\n(set-option :timeout 5000)\n{declarations}{}\n(assert {})\n(assert (and {} {}))\n(check-sat)\n",
            baseline::SEMANTICS,
            function.name,
            concrete.definitions.join("\n"),
            and(domains.clone()),
            pre.safe,
            pre.value
        ))
    } else {
        None
    };
    let pre = encoder.contracts(&function.requires, &env)?;
    if mode == ProofMode::Inline && !encoder.callees.is_empty() {
        return Err("preconditions cannot depend on a recursive function".into());
    }
    if function.decreases.is_some() {
        encoder.induction = Some(&function.name);
    }
    let admission_end = encoder.definitions.len();
    let body_start = encoder.assumptions.len();
    let body = encoder.term(&function.body, &env, false)?;
    env.insert("result".into(), body.value);
    let post_start = encoder.assumptions.len();
    let post = encoder.contracts(&function.ensures, &env)?;
    encoder.guard_assumptions(post_start, [&body.safe]);
    encoder.guard_assumptions(body_start, [&pre.safe, &pre.value]);
    if function.params.iter().any(|(_, ty)| *ty == Type::String) {
        *points = (0..function.params.len())
            .map(|i| encoder.strings.point_count(i))
            .collect();
    }
    for name in encoder.callees {
        let f = program.functions.iter().find(|f| f.name == name).unwrap();
        declarations.push_str(&format!(
            "(declare-fun callee_{} ({}) {})\n",
            f.name,
            f.params
                .iter()
                .map(|(_, t)| sort(*t))
                .collect::<Vec<_>>()
                .join(" "),
            sort(f.returns)
        ));
    }
    let mut prefix = format!(
        "; {}: {}\n(set-logic ALL)\n(set-option :timeout 5000)\n{declarations}{}\n(assert {})\n",
        baseline::SEMANTICS,
        function.name,
        encoder.definitions[..admission_end].join("\n"),
        and(domains)
    );
    let shared = prefix.len();
    let reachability = concrete_reachability.unwrap_or_else(|| {
        format!(
            "{prefix}(assert (and {} {}))\n(check-sat)\n",
            pre.safe, pre.value
        )
    });
    for definition in &encoder.definitions[admission_end..] {
        prefix.push_str(definition);
        prefix.push('\n');
    }
    if mode == ProofMode::Modular || !encoder.assumptions.is_empty() {
        prefix.push_str(&format!(
            "; modular: facts from independently verified callees\n(assert {})\n",
            and(encoder.assumptions)
        ));
    }
    writeln!(
        prefix,
        "(assert (or (not {}) (and {} (not (and {} {} {})))))\n(check-sat)",
        pre.safe, pre.value, body.safe, post.safe, post.value
    )
    .unwrap();
    Ok((reachability, prefix, shared))
}

mod proof_cache;

/// Session-local cache: no externally supplied proof results are accepted.
pub struct Verifier {
    solver: Solver,
    cache: BTreeMap<String, String>,
    mode: ProofMode,
}

impl Verifier {
    pub fn new(solver: &str) -> Self {
        Self {
            solver: Solver::new(solver),
            cache: BTreeMap::new(),
            mode: ProofMode::Inline,
        }
    }

    pub fn modular(solver: &str) -> Self {
        Self {
            solver: Solver::new(solver),
            cache: BTreeMap::new(),
            mode: ProofMode::Modular,
        }
    }

    pub(crate) fn bounded(mut self, cancel: Arc<AtomicBool>, deadline: Instant) -> Self {
        self.solver.budget = Some((cancel, deadline));
        self
    }

    pub fn prove(&mut self, source: &str, protected: Option<&str>) -> ProofRun {
        self.verify(source, protected, true, None)
    }

    pub fn prove_functions(&mut self, source: &str, protected: Option<&str>) -> ProofRun {
        self.verify(source, protected, false, None)
    }

    fn verify(
        &mut self,
        source: &str,
        protected: Option<&str>,
        examples: bool,
        build: Option<BuildProof<'_>>,
    ) -> ProofRun {
        let _proof = profile::span("proof.total");
        profile::count("proof.source_bytes", source.len());
        let start = Instant::now();
        let mut run = prove_cached(
            source,
            protected,
            &self.solver,
            &mut self.cache,
            self.mode,
            examples,
            build,
        );
        run.report.elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
        profile::count("proof.solver_queries", run.report.solver_queries);
        profile::count("proof.cache_hits", run.report.cache_hits);
        run
    }
}

pub fn prove(source: &str, protected: Option<&str>, solver: &str) -> ProofRun {
    Verifier::new(solver).prove(source, protected)
}

pub struct BuildOptions<'a> {
    pub cache_key: &'a str,
    pub native_c: bool,
}

pub enum BuildTarget {
    JavaScript,
    NativeC,
    NativeCLibrary,
    NativeLlvm,
    NativeDirect,
    NativeLibrary,
    Wasm,
    Other,
}

struct BuildProof<'a> {
    cache_key: &'a str,
    target: BuildTarget,
}

pub fn prove_build(
    source: &str,
    protected: &str,
    solver: &str,
    options: BuildOptions<'_>,
) -> ProofRun {
    let target = if options.native_c {
        BuildTarget::NativeC
    } else {
        BuildTarget::Other
    };
    prove_build_for(source, protected, solver, options.cache_key, target)
}

pub fn prove_build_for(
    source: &str,
    protected: &str,
    solver: &str,
    cache_key: &str,
    target: BuildTarget,
) -> ProofRun {
    let build = BuildProof { cache_key, target };
    Verifier::new(solver).verify(source, Some(protected), true, Some(build))
}

fn cached_solve(
    solver: &Solver,
    query: &str,
    cache: &mut BTreeMap<String, String>,
    report: &mut ProofReport,
) -> Result<String, String> {
    let key = format!("{}\n{query}", report.solver);
    if let Some(result) = cache.get(&key) {
        report.cache_hits += 1;
        return Ok(result.clone());
    }
    report.solver_queries += 1;
    let result = {
        let _solve = profile::span("proof.solve");
        solve(solver, query)?
    };
    remember(cache, key, &result);
    Ok(result)
}

fn remember(cache: &mut BTreeMap<String, String>, key: String, result: &str) {
    if result != "unknown" {
        if cache.len() >= 4096 {
            profile::count("proof.cache_clears", 1);
            cache.clear();
        }
        profile::count("proof.cache_insert_bytes", key.len() + result.len());
        cache.insert(key, result.to_owned());
    }
}

fn solve_pair(
    solver: &Solver,
    reach: &str,
    failure: &str,
    shared: usize,
    cache: &mut BTreeMap<String, String>,
    report: &mut ProofReport,
) -> Result<(String, String), String> {
    let first = format!("{}\n{reach}", report.solver);
    let second = format!("{}\n{failure}", report.solver);
    if report.proof_mode == ProofMode::Modular
        || cache.contains_key(&first)
        || cache.contains_key(&second)
    {
        return Ok((
            cached_solve(solver, reach, cache, report)?,
            cached_solve(solver, failure, cache, report)?,
        ));
    }
    let (prefix, admission) = reach.split_at(shared);
    let violation = failure
        .strip_prefix(prefix)
        .ok_or("inconsistent inline proof prefix")?;
    let input = [prefix, "(push 1)\n", admission, "(pop 1)\n", violation];
    report.solver_queries += 2;
    let _solve = profile::span("proof.solve");
    let output = process_parts(solver, &["-in", "-smt2"], &input)?;
    let mut lines = output.lines();
    let answer = |line: Option<&str>| match line {
        Some(s @ ("sat" | "unsat" | "unknown")) => Ok(s.to_owned()),
        _ => Err("expected two solver responses"),
    };
    let a = answer(lines.next())?;
    let b = answer(lines.next())?;
    if lines.next().is_some() {
        return Err("unexpected extra solver response".into());
    }
    remember(cache, first, &a);
    remember(cache, second, &b);
    Ok((a, b))
}

fn prove_cached(
    source: &str,
    protected: Option<&str>,
    solver: &Solver,
    cache: &mut BTreeMap<String, String>,
    mode: ProofMode,
    examples: bool,
    build: Option<BuildProof<'_>>,
) -> ProofRun {
    let mut run = ProofRun {
        counterexample_owners: BTreeMap::new(),
        report: ProofReport::new(baseline::hash(source), protected, mode),
        queries: BTreeMap::new(),
    };
    let mut program = match crate::syntax::parse(source) {
        Ok(p) => p,
        Err(e) => {
            run.fail(e);
            return run;
        }
    };
    if let Err(e) = engine::typecheck(&mut program)
        .and_then(|_| program.require_non_generic_functions("symbolic verification"))
    {
        run.fail(e);
        return run;
    }
    if let Some(options) = &build {
        let widths = &[
            Type::U16,
            Type::U32,
            Type::I8,
            Type::I16,
            Type::I32,
            Type::I64,
        ];
        let integers =
            |operation, conversions| program.check_integer_support(operation, widths, conversions);
        let support = match options.target {
            BuildTarget::JavaScript => {
                program.check_integer_widths("JavaScript code generation", widths, true)
            }
            BuildTarget::NativeC => crate::native::check_integers(&program, "code generation"),
            BuildTarget::NativeCLibrary => {
                crate::native::check_library(&program, "code generation")
            }
            BuildTarget::NativeLlvm => integers("LLVM code generation", true),
            BuildTarget::NativeDirect => integers("direct code generation", true),
            BuildTarget::NativeLibrary => {
                let abi = |t: Type| matches!(t, Type::Bool | Type::U8) || t.cases().is_some();
                if program
                    .functions
                    .iter()
                    .all(|f| abi(f.returns) && f.params.iter().all(|(_, ty)| abi(*ty)))
                {
                    integers("library code generation", false)
                } else {
                    program.reject_uncompiled_integers("code generation")
                }
            }
            BuildTarget::Wasm => program.check_integer_widths("Wasm code generation", widths, true),
            BuildTarget::Other => program.reject_uncompiled_integers("code generation"),
        };
        if let Err(e) = support {
            run.fail(e);
            return run;
        }
    }
    if let Some(protected) = protected
        && let Err(e) = baseline::compare(&program, protected)
    {
        run.fail(e);
        return run;
    }
    if let Some(e) = engine::unsupported_float_conversion(&program) {
        run.fail(Diagnostic::new(
            "unsupported",
            "symbolic verification supports floating-point conversion only to i8 or u8 in function bodies",
            e.start,
            e.end,
        ));
        return run;
    }
    if program.first_string.is_some() {
        if let Err(error) = strings::check_content(&program) {
            run.fail(error);
            return run;
        }
        run.report.trust.push("string proofs check lengths and bounds; host memory and evaluation budgets are not guaranteed");
    }
    if program.functions.is_empty() {
        run.fail(Diagnostic::new(
            "no-theorems",
            "prove requires at least one function",
            0,
            0,
        ));
        return run;
    }
    let version = {
        let _version = profile::span("proof.solver_version");
        process_parts(solver, &["-version"], &[""])
    };
    match version {
        Ok(version) if version.trim().starts_with("Z3 version ") => {
            run.report.solver = version.trim().into()
        }
        Ok(_) => {
            run.fail(Diagnostic::new(
                "solver",
                "unrecognized Z3 version response",
                0,
                0,
            ));
            return run;
        }
        Err(e) => {
            run.fail(Diagnostic::new("solver", e, 0, 0));
            return run;
        }
    }
    let persistent = build.zip(protected).and_then(|(options, trusted)| {
        proof_cache::ProofCache::open(&solver.path, &run.report.solver, options.cache_key, trusted)
    });
    if persistent.is_some() {
        run.report
            .trust
            .push("private proof cache supplied by the caller");
    }
    let ordered =
        mode == ProofMode::Modular || program.functions.iter().any(|f| f.decreases.is_some());
    let order = if ordered {
        dependency_order(&program)
    } else {
        (0..program.functions.len()).collect()
    };
    for index in order {
        let function = &program.functions[index];
        if solver.stopped() {
            run.fail(Diagnostic::new(
                "proof-inconclusive",
                "proof cancelled or deadline exceeded",
                function.body.start,
                function.body.end,
            ));
            break;
        }
        let _function = profile::function(&function.name);
        let dependencies = engine::dependencies(function)
            .into_iter()
            .collect::<Vec<_>>();
        let mut result = FunctionProof {
            name: function.name.clone(),
            status: "inconclusive",
            non_vacuity: "not-run".into(),
            counterexample_query: "not-run".into(),
            counterexample_replayed: false,
            dependencies,
            concrete_counterexample_query: None,
        };
        if ordered
            && result.dependencies.iter().any(|name| {
                !run.report
                    .functions
                    .iter()
                    .any(|f| f.name == *name && f.status == "verified")
            })
        {
            result.status = "blocked";
            run.fail(Diagnostic::new(
                "dependency-unverified",
                format!(
                    "`{}` depends on a function whose proof did not pass",
                    function.name
                ),
                function.body.start,
                function.body.end,
            ));
            run.report.functions.push(result);
            continue;
        }
        let outcome = (|| -> Result<(), String> {
            let mut points = Vec::new();
            let (reach, failure, shared) = encode_queries(&program, function, mode, &mut points)?;
            let mut solve = || solve_pair(solver, &reach, &failure, shared, cache, &mut run.report);
            let answers = if let Some(store) = &persistent {
                store
                    .verified(&reach, &failure, shared, solve)
                    .map(|(answers, hit)| {
                        if hit {
                            run.report.cache_hits += 2;
                            profile::count("proof.persistent_hits", 2);
                        }
                        answers
                    })
            } else {
                solve()
            };
            run.queries
                .insert(format!("{}.reachable.smt2", function.name), reach);
            let violation = format!("{}.violation.smt2", function.name);
            run.queries.insert(violation.clone(), failure);
            (result.non_vacuity, result.counterexample_query) = answers?;
            if result.counterexample_query == "sat" {
                let concrete_failure = if mode == ProofMode::Modular {
                    let (_, concrete, _) =
                        encode_queries(&program, function, ProofMode::Inline, &mut points)?;
                    let key = format!("{}.concrete-violation.smt2", function.name);
                    run.queries.insert(key.clone(), concrete);
                    let answer = cached_solve(solver, &run.queries[&key], cache, &mut run.report)?;
                    result.concrete_counterexample_query = Some(answer.clone());
                    if answer == "unsat" {
                        run.fail(Diagnostic::new("contract-insufficient", format!("`{}` is correct under concrete expansion, but cannot be proved using only its callees' published guarantees; strengthen those contracts explicitly", function.name), function.body.start, function.body.end));
                        return Ok(());
                    }
                    if answer != "sat" {
                        return Err(
                            "abstract counterexample found, but concrete classification is unknown"
                                .into(),
                        );
                    }
                    key
                } else {
                    violation
                };
                if !function.params.is_empty() {
                    run.report.solver_queries += 1;
                }
                let (inputs, query) = {
                    let _model = profile::span("proof.model");
                    model_with_labels(
                        &program,
                        solver,
                        &run.queries[&concrete_failure],
                        &function.params,
                        &points,
                    )?
                };
                run.queries
                    .insert(format!("{}.counterexample.smt2", function.name), query);
                let failure = engine::replay(function, &inputs, &program);
                let Some(mut failure) = failure else {
                    if function.decreases.is_some() {
                        run.fail(Diagnostic::new("contract-insufficient",
                            "the recursive contract does not establish the next step; strengthen the induction hypothesis",
                            function.body.start,function.body.end));
                        return Ok(());
                    }
                    return Err("solver counterexample did not reproduce in the interpreter".into());
                };
                if matches!(failure.code.as_str(), "execution-limit" | "allocation") {
                    return Err(failure.message);
                }
                run.counterexample_owners
                    .insert(run.report.diagnostics.len(), function.name.clone());
                failure.counterexample = Some(inputs);
                result.counterexample_replayed = true;
                result.status = "failed";
                run.fail(failure);
            } else if result.non_vacuity == "unsat" {
                result.status = "failed";
                run.fail(Diagnostic::new(
                    "vacuous-contract",
                    format!("`{}` admits no inputs", function.name),
                    function.body.start,
                    function.body.end,
                ));
            } else if result.non_vacuity == "sat" && result.counterexample_query == "unsat" {
                result.status = "verified";
            } else {
                return Err("solver returned unknown; no proof established".into());
            }
            Ok(())
        })();
        if let Err(e) = outcome {
            run.fail(Diagnostic::new(
                "proof-inconclusive",
                format!("{}: {e}", function.name),
                function.body.start,
                function.body.end,
            ));
        }
        run.report.functions.push(result);
    }
    if examples {
        let mut tests = Report::default();
        engine::run_tests(&program, &mut tests);
        run.report.tests_passed = tests.tests_passed;
        for diagnostic in tests.diagnostics {
            run.fail(diagnostic);
        }
    }
    run.report.query_sha256 = run
        .queries
        .iter()
        .map(|(name, query)| (name.clone(), baseline::hash(query)))
        .collect();
    run
}

pub(crate) fn dependency_order(program: &Program) -> Vec<usize> {
    fn visit(
        index: usize,
        program: &Program,
        seen: &mut std::collections::BTreeSet<usize>,
        order: &mut Vec<usize>,
    ) {
        if !seen.insert(index) {
            return;
        }
        for name in engine::dependencies(&program.functions[index]) {
            visit(
                program
                    .functions
                    .iter()
                    .position(|f| f.name == name)
                    .unwrap(),
                program,
                seen,
                order,
            );
        }
        order.push(index);
    }
    let mut order = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for index in 0..program.functions.len() {
        visit(index, program, &mut seen, &mut order);
    }
    order
}
