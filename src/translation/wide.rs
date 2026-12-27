use super::{Failure, Kind, Type, engine, scalar, syntax};
use serde_json::{Value, json};
use std::{
    io::{Read, Seek, Write},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use wait_timeout::ChildExt;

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

const PRINT: &[u8] = &[
    0x58, 0x48, 0x83, 0xc6, 31, 0xc6, 6, 10, 0xb9, 10, 0, 0, 0, 0x31, 0xd2, 0x48, 0xf7, 0xf1, 0x80,
    0xc2, 48, 0x48, 0xff, 0xce, 0x88, 0x16, 0x48, 0x85, 0xc0, 0x0f, 0x85, 0xea, 0xff, 0xff, 0xff,
    0x48, 0x8d, 0x54, 0x24, 32, 0x48, 0x29, 0xf2, 0xbf, 1, 0, 0, 0, 0x89, 0xf8, 0x0f, 5, 0x39,
    0xd0, 0x0f, 0x84,
];
const INVALID: &[u8] = &[0xbd, 4, 0, 0, 0, 0xe9, 5, 0, 0, 0];
const TRAP_AND_EXIT: &[u8] = &[0xbd, 3, 0, 0, 0, 0x89, 0xef, 0xb8, 60, 0, 0, 0, 0x0f, 5];
const READ_DECIMAL: &[u8] = &[
    0xe8, 93, 0, 0, 0, 0x3c, 32, 0x0f, 0x84, 0xf3, 0xff, 0xff, 0xff, 0x85, 0xc0, 0x0f, 0x88, 0xe2,
    0xff, 0xff, 0xff, 0x31, 0xdb, 0x3c, 43, 0x0f, 0x85, 5, 0, 0, 0, 0xe8, 62, 0, 0, 0, 0x2c, 48,
    0x3c, 9, 0x0f, 0x87, 0xba, 0xff, 0xff, 0xff, 0x48, 0x93, 0xb9, 10, 0, 0, 0, 0x48, 0xf7, 0xe1,
    0x0f, 0x82, 0xaa, 0xff, 0xff, 0xff, 0x48, 1, 0xc3, 0x0f, 0x82, 0xa1, 0xff, 0xff, 0xff, 0xba, 1,
    0, 0, 0, 0xe8, 17, 0, 0, 0, 0x85, 0xc0, 0x0f, 0x88, 8, 0, 0, 0, 0x3c, 32, 0x0f, 0x85, 0xc3,
    0xff, 0xff, 0xff, 0xc3, 0x31, 0xc0, 0x0f, 5, 0x85, 0xc0, 0x0f, 0x88, 0x7a, 0xff, 0xff, 0xff,
    0x0f, 0x84, 22, 0, 0, 0, 0x0f, 0xb6, 6, 0x3c, 9, 0x0f, 0x82, 10, 0, 0, 0, 0x3c, 13, 0x0f, 0x87,
    2, 0, 0, 0, 0xb0, 32, 0xc3, 0xff, 0xc8, 0xc3,
];

fn branch(code: &[u8], at: usize, target: usize) -> Result<(), Failure> {
    let rel = i32::from_le_bytes(code.get(at..at + 4).ok_or(UNKNOWN)?.try_into().unwrap());
    if (at + 4).checked_add_signed(rel as isize) != Some(target) {
        return Err(UNKNOWN);
    }
    Ok(())
}

enum Op {
    Input,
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
}

fn decode(code: &[u8]) -> Result<Vec<Op>, Failure> {
    let before_read = code.strip_suffix(READ_DECIMAL).ok_or(UNKNOWN)?;
    let before_trap = before_read.strip_suffix(TRAP_AND_EXIT).ok_or(UNKNOWN)?;
    let before_invalid = before_trap.strip_suffix(INVALID).ok_or(UNKNOWN)?;
    let restart = before_invalid.len().checked_sub(4).ok_or(UNKNOWN)?;
    branch(code, restart, 0)?;
    let body = code[..restart].strip_suffix(PRINT).ok_or(UNKNOWN)?;
    if !body.starts_with(&[
        0x48, 0x89, 0xe6, 0x31, 0xff, 0xba, 1, 0, 0, 0, 0x31, 0xed, 0xe8,
    ]) || body.get(17..22) != Some(&[0x48, 0x85, 0xdb, 0x0f, 0x85])
        || body.get(26..32) != Some(&[0xbd, 4, 0, 0, 0, 0xe8])
    {
        return Err(UNKNOWN);
    }
    branch(body, 13, before_read.len())?;
    branch(body, 22, before_invalid.len())?;
    branch(body, 32, before_read.len())?;
    let mut pc = 36;
    let mut ops = Vec::new();
    while pc < body.len() {
        if ops.len() == MAX_OPS {
            return Err(LIMIT);
        }
        let (op, size) = match &body[pc..] {
            [0x53, ..] => (Op::Input, 1),
            [0x48, 0xb8, imm @ ..] if imm.get(8) == Some(&0x50) => (
                Op::Literal(u64::from_le_bytes(imm[..8].try_into().unwrap())),
                11,
            ),
            [0x59, 0x58, 0x48, op, reg, 0x0f, 0x82, _, _, _, _, 0x50, ..] => {
                branch(body, pc + 7, before_trap.len())?;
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
                branch(body, pc + 7, before_trap.len())?;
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
    traps: Vec<String>,
    count: usize,
}

impl Formula {
    fn source(&mut self, expr: &syntax::Expr, arg: &str) -> Result<String, Failure> {
        let unsupported = ("unsupported", "expected straight-line u64 arithmetic");
        if expr.ty != Some(Type::U64) {
            return Err(unsupported);
        }
        self.count += 1;
        if self.count > MAX_OPS {
            return Err(LIMIT);
        }
        let id = self.count;
        match &expr.kind {
            Kind::Name(name) if name == arg => Ok("x".into()),
            Kind::Number(n) => Ok(format!(
                "(_ bv{} 64)",
                u64::try_from(n).map_err(|_| unsupported)?
            )),
            Kind::Binary(op, a, b) => {
                let a = self.source(a, arg)?;
                let b = self.source(b, arg)?;
                let value = match op.as_str() {
                    "+" | "-" | "*" => {
                        let op = match op.as_str() {
                            "+" => "bvadd",
                            "-" => "bvsub",
                            _ => "bvmul",
                        };
                        self.declarations.push_str(&format!("(define-fun w{id} () (_ BitVec 128) ({op} ((_ zero_extend 64) {a}) ((_ zero_extend 64) {b})))\n"));
                        self.traps
                            .push(format!("(bvugt w{id} (_ bv18446744073709551615 128))"));
                        format!("((_ extract 63 0) w{id})")
                    }
                    "/" | "%" => {
                        let op = if op == "/" { "bvudiv" } else { "bvurem" };
                        self.traps.push(format!("(= {b} (_ bv0 64))"));
                        format!("({op} {a} {b})")
                    }
                    _ => return Err(unsupported),
                };
                self.declarations
                    .push_str(&format!("(define-fun s{id} () (_ BitVec 64) {value})\n"));
                Ok(format!("s{id}"))
            }
            _ => Err(unsupported),
        }
    }

    fn machine(&mut self, ops: &[Op]) -> Result<String, Failure> {
        let mut stack = Vec::new();
        for (i, op) in ops.iter().enumerate() {
            let value = match op {
                Op::Input => "x".to_string(),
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
                    };
                    self.traps.push(trap);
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
        format!(
            "(ite (or false {}) (_ bv18446744073709551616 65) ((_ zero_extend 1) {result}))",
            self.traps.join(" ")
        )
    }
}

fn solve(query: &str, start: Instant, timeout: Duration) -> Result<String, Failure> {
    let mut input = tempfile::tempfile().map_err(|_| SOLVER)?;
    input
        .write_all(query.as_bytes())
        .and_then(|_| input.write_all(b"(echo \"done\")\n"))
        .and_then(|_| input.rewind())
        .map_err(|_| SOLVER)?;
    let remaining = timeout.checked_sub(start.elapsed()).ok_or(TIMEOUT)?;
    let mut child = Command::new(gilt::symbolic::solver_path())
        .args(["-in", "-smt2"])
        .stdin(input)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| SOLVER)?;
    if !matches!(child.wait_timeout(remaining), Ok(Some(_))) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(TIMEOUT);
    }
    let mut answer = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .take(129)
        .read_to_string(&mut answer)
        .map_err(|_| SOLVER)?;
    let output = child.wait_with_output().map_err(|_| SOLVER)?;
    if start.elapsed() >= timeout {
        return Err(TIMEOUT);
    }
    if !output.status.success() || !output.stderr.is_empty() || answer.len() > 128 {
        return Err(SOLVER);
    }
    answer
        .strip_suffix("done\n")
        .map(str::to_owned)
        .ok_or(SOLVER)
}

fn replay(ops: &[Op], x: u64, trace: &mut Vec<scalar::Event>) -> Option<u64> {
    let mut stack = Vec::new();
    for op in ops {
        let n = match op {
            Op::Input => x,
            Op::Literal(n) => *n,
            Op::Binary(arithmetic) => {
                let b = stack.pop()?;
                let a: u64 = stack.pop()?;
                let n = match arithmetic {
                    Add => a.checked_add(b),
                    Subtract => a.checked_sub(b),
                    Multiply => a.checked_mul(b),
                    Divide => a.checked_div(b),
                    Remainder => a.checked_rem(b),
                }?;
                trace.push(scalar::Event::Result(n));
                n
            }
        };
        stack.push(n);
    }
    stack.pop()
}

pub(super) fn check(
    program: &syntax::Program,
    f: &syntax::Function,
    code: &[u8],
    report: &mut Value,
    start: Instant,
    timeout: Duration,
) -> Result<(), Failure> {
    let timeout = timeout.min(Duration::from_secs(10));
    report["translation_checker"] = "linux-x86-64-u64-bv-v1".into();
    report["translation_timeout_ms"] = json!(timeout.as_millis());
    report["translation_solver"] = "z3".into();
    report["translation_trust"] = json!([
        "source parser and type checker",
        "bit-vector translation and x86-64 decoder",
        "fixed decimal I/O routines with successful reads and full writes",
        "Z3 unsatisfiability answer"
    ]);
    report["translation_operation_limit"] = MAX_OPS.into();
    report["certificate_replay"] = "not-run".into();
    if start.elapsed() >= timeout {
        return Err(TIMEOUT);
    }
    let arg = &f.params[0].0;
    let mut spec = Formula::default();
    let result = spec.source(&f.body, arg)?;
    let expected = spec.outcome(&result);
    let machine = decode(code)?;
    let mut decoded = Formula::default();
    let result = decoded.machine(&machine)?;
    let actual = decoded.outcome(&result);
    let mut query = String::from("(set-logic QF_BV)\n(declare-const x (_ BitVec 64))\n");
    query.push_str(&spec.declarations);
    query.push_str(&decoded.declarations);
    query.push_str(&format!(
        "(assert (distinct {expected} {actual}))\n(check-sat)\n"
    ));
    report["translation_query_sha256"] = gilt::baseline::hash(&query).into();
    match solve(&query, start, timeout)?.as_str() {
        "unsat\n" => {
            report["inputs_checked"] = (1u128 << 64).to_string().into();
            return Ok(());
        }
        "sat\n" => (),
        _ => return Err(SOLVER),
    }
    query.push_str("(get-value (x))\n");
    let answer = solve(&query, start, timeout)?;
    let hex = answer
        .strip_prefix("sat\n((x #x")
        .and_then(|v| v.strip_suffix("))\n"))
        .filter(|v| v.len() == 16)
        .ok_or(SOLVER)?;
    let x = u64::from_str_radix(hex, 16).map_err(|_| SOLVER)?;
    let env = engine::Env::from([(arg.clone(), engine::Value::Number(x.into()))]);
    let expected = match engine::eval(&f.body, &env, program, false) {
        Ok(engine::Value::Number(n)) => Some(u64::try_from(n).map_err(|_| SOLVER)?),
        Err(e) if e.code == "arithmetic" => None,
        _ => return Err(("incomplete", "source evaluation failed")),
    };
    let mut trace = Vec::new();
    let actual = replay(&machine, x, &mut trace);
    if expected == actual {
        return Err(("incomplete", "translation witness did not reproduce"));
    }
    let expr =
        scalar::divergence(&f.body, &env, program, &mut trace.into_iter()).unwrap_or(&f.body);
    report["expression"] = json!({"start":expr.start,"end":expr.end});
    report["input"] = x.into();
    report["expected"] = expected.map_or(json!("arithmetic trap"), Value::from);
    report["expected_exit"] = json!(if expected.is_some() { 0 } else { 3 });
    report["actual"] = actual.map_or_else(String::new, |n| format!("{n}\n")).into();
    report["exit"] = json!(if actual.is_some() { 0 } else { 3 });
    Err(("failed", "output or exit status differs from source"))
}
