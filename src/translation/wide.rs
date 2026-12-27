use super::{Failure, Kind, Type, engine, scalar, syntax};
use serde_json::{Value, json};
use std::{
    io::{Read, Seek, Write},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use wait_timeout::ChildExt;

#[path = "calls.rs"]
pub(super) mod calls;

pub(super) fn signature(f: &syntax::Function) -> bool {
    (1..=16).contains(&f.params.len())
        && f.params.iter().all(|(_, ty)| *ty == Type::U64)
        && matches!(f.returns, Type::U64 | Type::Bool)
}

const UNKNOWN: Failure = (
    "unsupported",
    "unsupported u64 instruction, stack or control flow",
);
const LIMIT: Failure = ("incomplete", "u64 operation budget exhausted");
const TIMEOUT: Failure = (
    "timed-out",
    "translation validation exceeded its time limit",
);
const SOLVER: Failure = (
    "incomplete",
    "Z3 failed or returned an inconclusive translation result",
);
const MAX_OPS: usize = 256;
const SOLVER_ARGS: [&str; 2] = ["-in", "-smt2"];

pub(super) const CONVERT: &[u8] = &[
    0x48, 0x83, 0xc6, 31, 0xc6, 6, 10, 0xb9, 10, 0, 0, 0, 0x31, 0xd2, 0x48, 0xf7, 0xf1, 0x80, 0xc2,
    48, 0x48, 0xff, 0xce, 0x88, 0x16, 0x48, 0x85, 0xc0, 0x0f, 0x85, 0xea, 0xff, 0xff, 0xff,
];
pub(super) const WRITE: &[u8] = &[
    0x48, 0x8d, 0x54, 0x24, 32, 0x48, 0x29, 0xf2, 0xbf, 1, 0, 0, 0, 0x89, 0xf8, 0x0f, 5, 0x39,
    0xd0, 0x0f, 0x84,
];
const INVALID: &[u8] = &[0xbd, 4, 0, 0, 0, 0xe9, 5, 0, 0, 0];
pub(super) const TRAP_AND_EXIT: &[u8] = &[0xbd, 3, 0, 0, 0, 0x89, 0xef, 0xb8, 60, 0, 0, 0, 0x0f, 5];
pub(super) const READ_DECIMAL: &[u8] = &[
    0xe8, 93, 0, 0, 0, 0x3c, 32, 0x0f, 0x84, 0xf3, 0xff, 0xff, 0xff, 0x85, 0xc0, 0x0f, 0x88, 0xe2,
    0xff, 0xff, 0xff, 0x31, 0xdb, 0x3c, 43, 0x0f, 0x85, 5, 0, 0, 0, 0xe8, 62, 0, 0, 0, 0x2c, 48,
    0x3c, 9, 0x0f, 0x87, 0xba, 0xff, 0xff, 0xff, 0x48, 0x93, 0xb9, 10, 0, 0, 0, 0x48, 0xf7, 0xe1,
    0x0f, 0x82, 0xaa, 0xff, 0xff, 0xff, 0x48, 1, 0xc3, 0x0f, 0x82, 0xa1, 0xff, 0xff, 0xff, 0xba, 1,
    0, 0, 0, 0xe8, 17, 0, 0, 0, 0x85, 0xc0, 0x0f, 0x88, 8, 0, 0, 0, 0x3c, 32, 0x0f, 0x85, 0xc3,
    0xff, 0xff, 0xff, 0xc3, 0x31, 0xc0, 0x0f, 5, 0x85, 0xc0, 0x0f, 0x88, 0x7a, 0xff, 0xff, 0xff,
    0x0f, 0x84, 22, 0, 0, 0, 0x0f, 0xb6, 6, 0x3c, 9, 0x0f, 0x82, 10, 0, 0, 0, 0x3c, 13, 0x0f, 0x87,
    2, 0, 0, 0, 0xb0, 32, 0xc3, 0xff, 0xc8, 0xc3,
];

fn destination(code: &[u8], at: usize) -> Result<usize, Failure> {
    super::relative_target(code, at).ok_or(UNKNOWN)
}

fn branch(code: &[u8], at: usize, target: usize) -> Result<(), Failure> {
    if destination(code, at)? != target {
        return Err(UNKNOWN);
    }
    Ok(())
}

enum Op {
    Input(usize),
    Call(usize, Vec<Op>),
    Select(Vec<Op>, Vec<Op>, bool),
    Check { normal: bool, exit: u8 },
    Literal(u64),
    Binary(Arithmetic),
}

use Arithmetic::*;
enum Arithmetic {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Compare(u8),
}

fn runner<'a>(code: &'a [u8], output_tag: &[u8]) -> Result<(&'a [u8], usize, usize), Failure> {
    let before_read = code.strip_suffix(READ_DECIMAL).ok_or(UNKNOWN)?;
    let before_trap = before_read.strip_suffix(TRAP_AND_EXIT).ok_or(UNKNOWN)?;
    let before_invalid = before_trap.strip_suffix(INVALID).ok_or(UNKNOWN)?;
    let restart = before_invalid.len().checked_sub(4).ok_or(UNKNOWN)?;
    branch(code, restart, 0)?;
    let tail = code[..restart]
        .strip_suffix(WRITE)
        .and_then(|code| code.strip_suffix(output_tag))
        .and_then(|code| code.strip_suffix(CONVERT))
        .ok_or(UNKNOWN)?;
    Ok((tail, before_read.len(), before_trap.len()))
}

fn decode(code: &[u8], arity: usize) -> Result<Vec<Op>, Failure> {
    let (tail, read, trap) = runner(code, &[])?;
    let (body, slots) = match tail.strip_suffix(&[0x58, 0x48, 0x89, 0xf4]) {
        Some(body) => (body, arity),
        None if arity == 1 => (tail.strip_suffix(&[0x58]).ok_or(UNKNOWN)?, 0),
        _ => return Err(UNKNOWN),
    };
    if !body.starts_with(&[
        0x48, 0x89, 0xe6, 0x31, 0xff, 0xba, 1, 0, 0, 0, 0x31, 0xed, 0xe8,
    ]) || body.get(17..22) != Some(&[0x48, 0x85, 0xdb, 0x0f, 0x85])
        || body.get(26..32) != Some(&[0xbd, 4, 0, 0, 0, 0xe8])
    {
        return Err(UNKNOWN);
    }
    branch(body, 13, read)?;
    branch(body, 22, trap - INVALID.len())?;
    branch(body, 32, read)?;
    let mut pc = 36;
    for slot in 0..slots {
        if slot > 0 {
            if body.get(pc) != Some(&0xe8) {
                return Err(UNKNOWN);
            }
            branch(body, pc + 1, read)?;
            pc += 5;
        }
        if body.get(pc) != Some(&0x53) {
            return Err(UNKNOWN);
        }
        pc += 1;
    }
    let mut budget = MAX_OPS;
    block(body, pc, slots, trap, &mut budget, None)
}

fn block(
    body: &[u8],
    mut pc: usize,
    slots: usize,
    trap: usize,
    budget: &mut usize,
    mut image: Option<&mut calls::Image<'_>>,
) -> Result<Vec<Op>, Failure> {
    let mut ops = Vec::new();
    while pc < body.len() {
        *budget = budget.checked_sub(1).ok_or(LIMIT)?;
        let (op, size) = match &body[pc..] {
            [0xe8, _, _, _, _, 0x50, ..] if image.is_some() => {
                let target = destination(body, pc + 1)?;
                (
                    image
                        .as_deref_mut()
                        .ok_or(UNKNOWN)?
                        .expand(target, budget)?,
                    6,
                )
            }
            [0xff, 0xb5, offset @ ..] if image.is_some() && offset.len() >= 4 => {
                let displacement = i32::from_le_bytes(offset[..4].try_into().unwrap());
                let slot = (0..slots)
                    .find(|i| displacement == 16 + 8 * (slots - 1 - i) as i32)
                    .ok_or(UNKNOWN)?;
                (Op::Input(slot), 6)
            }
            [0x68, n @ 0..=1, 0, 0, 0, ..] if image.is_some() => (Op::Literal((*n).into()), 5),
            [0x53, ..] if image.is_none() => (Op::Input(slots.saturating_sub(1)), 1),
            [0xff, 0xb6, offset @ ..] if image.is_none() && offset.len() >= 4 => {
                let displacement = i32::from_le_bytes(offset[..4].try_into().unwrap());
                let slot = (0..slots)
                    .find(|i| displacement == -8 * (*i as i32 + 1))
                    .ok_or(UNKNOWN)?;
                (Op::Input(slot), 6)
            }
            [
                0x59,
                0x58,
                0x48,
                0x39,
                0xc8,
                0x0f,
                cc @ 0x92..=0x97,
                0xc0,
                0x0f,
                0xb6,
                0xc0,
                0x50,
                ..,
            ] => (Op::Binary(Compare(cc - 0x90)), 12),
            [0x58, 0x85, 0xc0, 0x0f, cc @ (0x84 | 0x85), ..] => {
                let other = destination(body, pc + 5)?;
                if other == trap || other == trap - INVALID.len() {
                    ops.push(Op::Check {
                        normal: *cc == 0x84,
                        exit: if other == trap { 3 } else { 4 },
                    });
                    pc += 9;
                    continue;
                }
                if other < pc + 14 || other > body.len() || body[other - 5] != 0xe9 {
                    return Err(UNKNOWN);
                }
                let end = destination(body, other - 4)?;
                if end < other || end > body.len() {
                    return Err(UNKNOWN);
                }
                let yes = block(
                    &body[..other - 5],
                    pc + 9,
                    slots,
                    trap,
                    budget,
                    image.as_deref_mut(),
                )?;
                let no = block(
                    &body[..end],
                    other,
                    slots,
                    trap,
                    budget,
                    image.as_deref_mut(),
                )?;
                (Op::Select(yes, no, *cc == 0x84), end - pc)
            }
            [0x48, 0xb8, imm @ ..] if imm.get(8) == Some(&0x50) => (
                Op::Literal(u64::from_le_bytes(imm[..8].try_into().unwrap())),
                11,
            ),
            [0x59, 0x58, 0x48, op, reg, 0x0f, 0x82, _, _, _, _, 0x50, ..] => {
                branch(body, pc + 7, trap)?;
                let arithmetic = match (*op, *reg) {
                    (1, 0xc8) => Add,
                    (0x29, 0xc8) => Subtract,
                    (0xf7, 0xe1) => Multiply,
                    _ => return Err(UNKNOWN),
                };
                (Op::Binary(arithmetic), 12)
            }
            [
                0x59,
                0x58,
                0x48,
                0x85,
                0xc9,
                0x0f,
                0x84,
                _,
                _,
                _,
                _,
                0x31,
                0xd2,
                0x48,
                0xf7,
                0xf1,
                tail @ ..,
            ] => {
                branch(body, pc + 7, trap)?;
                match tail {
                    [0x50, ..] => (Op::Binary(Divide), 17),
                    [0x48, 0x89, 0xd0, 0x50, ..] => (Op::Binary(Remainder), 20),
                    _ => return Err(UNKNOWN),
                }
            }
            _ => return Err(UNKNOWN),
        };
        ops.push(op);
        pc += size;
    }
    Ok(ops)
}

#[derive(Default)]
struct Formula {
    declarations: String,
    exits: Vec<(String, u8)>,
    count: usize,
}

struct Frame<'a> {
    program: &'a syntax::Program,
    function: &'a syntax::Function,
    args: &'a [String],
    depth: usize,
}

impl Formula {
    fn source(
        &mut self,
        expr: &syntax::Expr,
        f: &Frame<'_>,
        path: &str,
    ) -> Result<String, Failure> {
        let unsupported = (
            "unsupported",
            "expected guarded u64 arithmetic or acyclic scalar calls",
        );
        if !matches!(expr.ty, Some(Type::U64 | Type::Bool))
            && !matches!(expr.kind, Kind::Number(_) | Kind::Name(_))
        {
            return Err(unsupported);
        }
        self.count += 1;
        if self.count > MAX_OPS {
            return Err(LIMIT);
        }
        let id = self.count;
        let value = match &expr.kind {
            Kind::Name(name) => {
                return f
                    .function
                    .params
                    .iter()
                    .position(|(arg, _)| arg == name)
                    .map(|i| f.args[i].clone())
                    .ok_or(unsupported);
            }
            Kind::Call(name, args) if f.program.functions.len() > 1 => {
                if f.depth >= f.program.functions.len() {
                    return Err(unsupported);
                }
                let function = f
                    .program
                    .functions
                    .iter()
                    .find(|g| g.name == *name)
                    .ok_or(unsupported)?;
                let args = args
                    .iter()
                    .map(|arg| self.source(arg, f, path))
                    .collect::<Result<Vec<_>, _>>()?;
                let callee = Frame {
                    program: f.program,
                    function,
                    args: &args,
                    depth: f.depth + 1,
                };
                return self.source(&function.body, &callee, path);
            }
            Kind::Bool(b) => return Ok(format!("(_ bv{} 64)", u8::from(*b))),
            Kind::Number(n) => {
                return Ok(format!(
                    "(_ bv{} 64)",
                    u64::try_from(n).map_err(|_| unsupported)?
                ));
            }
            Kind::Not(x) => format!("(bvxor {} (_ bv1 64))", self.source(x, f, path)?),
            Kind::If(c, a, b) => {
                let c = self.source(c, f, path)?;
                let yes = self.source(a, f, &format!("(and {path} (= {c} (_ bv1 64)))"))?;
                let no = self.source(b, f, &format!("(and {path} (= {c} (_ bv0 64)))"))?;
                format!("(ite (= {c} (_ bv1 64)) {yes} {no})")
            }
            Kind::Binary(op, a, b) if op == "&&" || op == "||" => {
                let a = self.source(a, f, path)?;
                let take = format!("(= {a} (_ bv{} 64))", u8::from(op == "&&"));
                let b = self.source(b, f, &format!("(and {path} {take})"))?;
                format!("(ite {take} {b} {a})")
            }
            Kind::Binary(op, a, b) => {
                let a = self.source(a, f, path)?;
                let b = self.source(b, f, path)?;
                match op.as_str() {
                    "+" | "-" | "*" => {
                        let op = match op.as_str() {
                            "+" => "bvadd",
                            "-" => "bvsub",
                            _ => "bvmul",
                        };
                        self.declarations.push_str(&format!("(define-fun w{id} () (_ BitVec 128) ({op} ((_ zero_extend 64) {a}) ((_ zero_extend 64) {b})))\n"));
                        self.exits.push((
                            format!("(and {path} (bvugt w{id} (_ bv18446744073709551615 128)))"),
                            3,
                        ));
                        format!("((_ extract 63 0) w{id})")
                    }
                    "/" | "%" => {
                        let op = if op == "/" { "bvudiv" } else { "bvurem" };
                        self.exits
                            .push((format!("(and {path} (= {b} (_ bv0 64)))"), 3));
                        format!("({op} {a} {b})")
                    }
                    cmp => {
                        let pred = match cmp {
                            "==" => "=",
                            "!=" => "distinct",
                            "<" => "bvult",
                            ">" => "bvugt",
                            "<=" => "bvule",
                            ">=" => "bvuge",
                            _ => return Err(unsupported),
                        };
                        format!("(ite ({pred} {a} {b}) (_ bv1 64) (_ bv0 64))")
                    }
                }
            }
            _ => return Err(unsupported),
        };
        self.declarations
            .push_str(&format!("(define-fun s{id} () (_ BitVec 64) {value})\n"));
        Ok(format!("s{id}"))
    }

    fn machine(&mut self, ops: &[Op], path: &str, args: &[String]) -> Result<String, Failure> {
        let mut stack = Vec::new();
        for op in ops {
            self.count += 1;
            let i = self.count;
            let value = match op {
                Op::Input(slot) => args[*slot].clone(),
                Op::Call(arity, body) => {
                    let args = stack.split_off(stack.len().checked_sub(*arity).ok_or(UNKNOWN)?);
                    self.machine(body, path, &args)?
                }
                Op::Check { normal, exit } => {
                    let c = stack.pop().ok_or(UNKNOWN)?;
                    let pred = if *normal { "=" } else { "distinct" };
                    self.exits.push((
                        format!("(and {path} ({pred} ((_ extract 31 0) {c}) (_ bv0 32)))"),
                        *exit,
                    ));
                    continue;
                }
                Op::Select(yes, no, normal) => {
                    let c = stack.pop().ok_or(UNKNOWN)?;
                    let pred = if *normal { "distinct" } else { "=" };
                    let take = format!("({pred} ((_ extract 31 0) {c}) (_ bv0 32))");
                    let a = self.machine(yes, &format!("(and {path} {take})"), args)?;
                    let b = self.machine(no, &format!("(and {path} (not {take}))"), args)?;
                    format!("(ite {take} {a} {b})")
                }
                Op::Literal(n) => format!("(_ bv{n} 64)"),
                Op::Binary(arithmetic) => {
                    let b = stack.pop().ok_or(UNKNOWN)?;
                    let a = stack.pop().ok_or(UNKNOWN)?;
                    let (value, trap) = match arithmetic {
                        Add => (format!("(bvadd {a} {b})"), format!("(bvult m{i} {a})")),
                        Subtract => (format!("(bvsub {a} {b})"), format!("(bvult {a} {b})")),
                        Multiply => (
                            format!("(bvmul {a} {b})"),
                            format!(
                                "(distinct ((_ extract 127 64) (bvmul ((_ zero_extend 64) {a}) ((_ zero_extend 64) {b}))) (_ bv0 64))"
                            ),
                        ),
                        Divide => (format!("(bvudiv {a} {b})"), format!("(= {b} (_ bv0 64))")),
                        Remainder => (format!("(bvurem {a} {b})"), format!("(= {b} (_ bv0 64))")),
                        Compare(cc) => {
                            let pred = ["bvult", "bvuge", "=", "distinct", "bvule", "bvugt"]
                                [usize::from(cc - 2)];
                            (
                                format!("(ite ({pred} {a} {b}) (_ bv1 64) (_ bv0 64))"),
                                "false".into(),
                            )
                        }
                    };
                    self.exits.push((format!("(and {path} {trap})"), 3));
                    value
                }
            };
            let name = format!("m{i}");
            self.declarations
                .push_str(&format!("(define-fun {name} () (_ BitVec 64) {value})\n"));
            stack.push(name);
        }
        let [result] = stack.as_slice() else {
            return Err(UNKNOWN);
        };
        Ok(result.clone())
    }

    fn outcome(&self, result: &str) -> String {
        self.exits.iter().rev().fold(
            format!("((_ zero_extend 1) {result})"),
            |next, (test, exit)| {
                let status = if *exit == 3 { TRAP } else { REJECT };
                format!("(ite {test} {status} {next})")
            },
        )
    }
}

const TRAP: &str = "(_ bv18446744073709551616 65)";
const REJECT: &str = "(_ bv18446744073709551617 65)";

fn solve(query: &str, start: Instant, timeout: Duration) -> Result<String, Failure> {
    let mut input = tempfile::tempfile().map_err(|_| SOLVER)?;
    input
        .write_all(query.as_bytes())
        .and_then(|_| input.write_all(b"(echo \"done\")\n"))
        .and_then(|_| input.rewind())
        .map_err(|_| SOLVER)?;
    let remaining = || timeout.saturating_sub(start.elapsed());
    if remaining().is_zero() {
        return Err(TIMEOUT);
    }
    let mut child = Command::new(gilt::symbolic::solver_path())
        .args(SOLVER_ARGS)
        .stdin(input)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| SOLVER)?;
    let Ok(Some(status)) = child.wait_timeout(remaining()) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(TIMEOUT);
    };
    if !status.success() {
        return Err(SOLVER);
    }
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .spawn(move || {
            let mut answer = String::new();
            let result = child
                .stdout
                .unwrap()
                .take(1025)
                .read_to_string(&mut answer)
                .and_then(|_| child.stderr.unwrap().read(&mut [0]))
                .map(|errors| (answer, errors));
            let _ = send.send(result);
        })
        .map_err(|_| SOLVER)?;
    let (answer, errors) = receive
        .recv_timeout(remaining())
        .map_err(|_| SOLVER)?
        .map_err(|_| SOLVER)?;
    if start.elapsed() >= timeout {
        return Err(TIMEOUT);
    }
    if errors != 0 || answer.len() > 1024 {
        return Err(SOLVER);
    }
    answer
        .strip_suffix("done\n")
        .map(str::to_owned)
        .ok_or(SOLVER)
}

fn replay(ops: &[Op], x: &[u64], trace: &mut Vec<scalar::Event>) -> Result<u64, u8> {
    let mut stack = Vec::new();
    for op in ops {
        let n = match op {
            Op::Input(slot) => x[*slot],
            Op::Call(arity, body) => {
                let args = stack.split_off(stack.len() - arity);
                let n = replay(body, &args, &mut Vec::new())?;
                trace.push(scalar::Event::Result(n));
                n
            }
            Op::Check { normal, exit } => {
                let accepted = (stack.pop().unwrap() as u32 != 0) == *normal;
                trace.push(scalar::Event::Decision(accepted));
                if !accepted {
                    return Err(*exit);
                }
                continue;
            }
            Op::Select(yes, no, normal) => {
                let take = (stack.pop().unwrap() as u32 != 0) == *normal;
                trace.push(scalar::Event::Decision(take));
                replay(if take { yes } else { no }, x, trace)?
            }
            Op::Literal(n) => *n,
            Op::Binary(arithmetic) => {
                let b = stack.pop().unwrap();
                let a: u64 = stack.pop().unwrap();
                let n = match arithmetic {
                    Add => a.checked_add(b),
                    Subtract => a.checked_sub(b),
                    Multiply => a.checked_mul(b),
                    Divide => a.checked_div(b),
                    Remainder => a.checked_rem(b),
                    Compare(cc) => Some(u64::from(scalar::condition(*cc, a, b).unwrap())),
                }
                .ok_or(3)?;
                trace.push(scalar::Event::Result(n));
                n
            }
        };
        stack.push(n);
    }
    Ok(stack.pop().unwrap())
}

pub(super) fn check(
    program: &syntax::Program,
    f: &syntax::Function,
    elf: &[u8],
    report: &mut Value,
    start: Instant,
    timeout: Duration,
) -> Result<(), Failure> {
    let timeout = timeout.min(Duration::from_secs(10));
    configure(report, timeout, "linux-x86-64-u64-bv-v2");
    let code = super::load(elf, 32).ok_or(("unsupported", "expected a direct Linux x86-64 ELF"))?;
    check_entry(
        program,
        f,
        || decode(code, f.params.len()),
        report,
        start,
        timeout,
    )
}

fn configure(report: &mut Value, timeout: Duration, checker: &str) {
    report["translation_checker"] = checker.into();
    report["translation_timeout_ms"] = json!(timeout.as_millis());
    report["translation_solver"] = "z3".into();
    let solver = gilt::symbolic::solver_path();
    let executable = crate::build::tool_path(&solver).and_then(|path| path.canonicalize().ok());
    report["translation_solver_path"] = solver.into();
    report["translation_solver_executable"] = json!(executable);
    report["translation_solver_args"] = json!(SOLVER_ARGS);
    report["translation_trust"] = json!([
        "source parser and type checker",
        "bit-vector translation and x86-64 decoder",
        "fixed decimal I/O routines with successful reads and full writes",
        "Z3 admission and equivalence answers"
    ]);
    report["translation_operation_limit"] = MAX_OPS.into();
}

fn check_entry(
    program: &syntax::Program,
    f: &syntax::Function,
    decode: impl FnOnce() -> Result<Vec<Op>, Failure>,
    report: &mut Value,
    start: Instant,
    timeout: Duration,
) -> Result<(), Failure> {
    if start.elapsed() >= timeout {
        return Err(TIMEOUT);
    }
    let arity = f.params.len();
    let mut query = String::from("(set-logic QF_BV)\n");
    for i in 0..arity {
        query.push_str(&format!("(declare-const x{i} (_ BitVec 64))\n"));
    }
    let mut spec = Formula::default();
    let args = (0..arity).map(|i| format!("x{i}")).collect::<Vec<_>>();
    let frame = Frame {
        program,
        function: f,
        args: &args,
        depth: 1,
    };
    for pre in &f.requires {
        let value = spec.source(pre, &frame, "true")?;
        spec.exits.push((format!("(= {value} (_ bv0 64))"), 4));
    }
    if !f.requires.is_empty() {
        let admission = spec.outcome("(_ bv0 64)");
        let checks = format!(
            "{query}{}(assert (= {admission} (_ bv0 65)))\n(check-sat)\n",
            spec.declarations
        );
        report["translation_admission_sha256"] = gilt::baseline::hash(&checks).into();
        report["translation_admission"] = "incomplete".into();
        match solve(&checks, start, timeout)?.as_str() {
            "sat\n" => (),
            "unsat\n" => {
                report["translation_admission"] = "unsat".into();
                return Err(("failed", "preconditions admit no input"));
            }
            _ => return Err(SOLVER),
        }
    }
    report["translation_admission"] = "sat".into();
    let result = spec.source(&f.body, &frame, "true")?;
    let expected = spec.outcome(&result);
    let machine = decode()?;
    let mut decoded = Formula::default();
    let result = decoded.machine(&machine, "true", &args)?;
    let actual = decoded.outcome(&result);
    query.push_str(&spec.declarations);
    query.push_str(&decoded.declarations);
    query.push_str(&format!(
        "(assert (distinct {expected} {actual}))\n(check-sat)\n"
    ));
    report["translation_query_sha256"] = gilt::baseline::hash(&query).into();
    match solve(&query, start, timeout)?.as_str() {
        "unsat\n" => {
            report["inputs_checked"] = (num_bigint::BigUint::from(1u8) << (64 * arity))
                .to_string()
                .into();
            return Ok(());
        }
        "sat\n" => (),
        _ => return Err(SOLVER),
    }
    for i in 0..arity {
        query.push_str(&format!("(get-value (x{i}))\n"));
    }
    let answer = solve(&query, start, timeout)?;
    let mut lines = answer.strip_prefix("sat\n").ok_or(SOLVER)?.lines();
    let mut inputs = Vec::new();
    let mut env = engine::Env::new();
    for (i, (arg, _)) in f.params.iter().enumerate() {
        let hex = lines
            .next()
            .ok_or(SOLVER)?
            .strip_prefix(&format!("((x{i} #x"))
            .and_then(|v| v.strip_suffix("))"))
            .filter(|v| v.len() == 16)
            .ok_or(SOLVER)?;
        let x = u64::from_str_radix(hex, 16).map_err(|_| SOLVER)?;
        inputs.push(x);
        env.insert(arg.clone(), engine::Value::Number(x.into()));
    }
    if lines.next().is_some() {
        return Err(SOLVER);
    }
    let mut computation = program.clone();
    for function in &mut computation.functions {
        function.ensures.clear();
    }
    let program = &computation;
    let mut trace = Vec::new();
    let actual = replay(&machine, &inputs, &mut trace);
    let mut events = trace.into_iter();
    let mut divergence = None;
    let mut admitted = true;
    for pre in &f.requires {
        let Ok(engine::Value::Bool(pass)) = engine::eval(pre, &env, program, true) else {
            return Err(SOLVER);
        };
        divergence = divergence.or_else(|| scalar::divergence(pre, &env, program, &mut events));
        if events.next() != Some(scalar::Event::Decision(pass)) || !pass {
            divergence.get_or_insert(pre);
        }
        if !pass {
            admitted = false;
            break;
        }
    }
    let expected = if !admitted {
        Err(4)
    } else {
        match engine::eval(&f.body, &env, program, false) {
            Ok(engine::Value::Number(n)) => Ok(u64::try_from(n).map_err(|_| SOLVER)?),
            Ok(engine::Value::Bool(b)) => Ok(u64::from(b)),
            Err(e) if e.code == "arithmetic" => Err(3),
            _ => return Err(("incomplete", "source evaluation failed")),
        }
    };
    if expected == actual {
        return Err(("incomplete", "translation witness did not reproduce"));
    }
    let expr = divergence
        .or_else(|| scalar::divergence(&f.body, &env, program, &mut events))
        .unwrap_or(&f.body);
    report["expression"] = json!({"start":expr.start,"end":expr.end});
    report["input"] = if arity == 1 {
        inputs[0].into()
    } else {
        json!(inputs)
    };
    report["expected"] = expected.map_or_else(
        |exit| {
            if exit == 4 {
                json!("rejected")
            } else {
                json!("arithmetic trap")
            }
        },
        Value::from,
    );
    report["expected_exit"] = json!(expected.err().unwrap_or(0));
    report["actual"] = actual
        .map_or_else(|_| String::new(), |n| format!("{n}\n"))
        .into();
    report["exit"] = json!(actual.err().unwrap_or(0));
    Err(("failed", "output or exit status differs from source"))
}
