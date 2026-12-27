use super::{Failure, Kind, engine, syntax};
use syntax::{Expr, Program};

pub(super) fn supported(expr: &Expr) -> bool {
    match &expr.kind {
        Kind::Number(_) | Kind::Name(_) | Kind::Bool(_) => true,
        Kind::Not(x) => supported(x),
        Kind::Binary(_, x, y) => supported(x) && supported(y),
        Kind::If(c, x, y) => supported(c) && supported(x) && supported(y),
        _ => false,
    }
}

#[derive(PartialEq)]
pub(super) enum Event {
    Decision(bool),
    Result(u64),
}

pub(super) fn divergence<'a>(
    expr: &'a Expr,
    env: &engine::Env,
    program: &Program,
    trace: &mut impl Iterator<Item = Event>,
) -> Option<&'a Expr> {
    let eval = |x| engine::eval(x, env, program, false);
    let mut visit = |x| divergence(x, env, program, trace);
    match &expr.kind {
        Kind::If(c, yes, no) => {
            if let Some(bad) = visit(c) {
                return Some(bad);
            }
            let take = matches!(eval(c), Ok(engine::Value::Bool(true)));
            if trace.next() != Some(Event::Decision(take)) {
                return Some(c);
            }
            return divergence(if take { yes } else { no }, env, program, trace);
        }
        Kind::Binary(op, left, right) if op == "&&" || op == "||" => {
            if let Some(bad) = visit(left) {
                return Some(bad);
            }
            let take = matches!(eval(left), Ok(engine::Value::Bool(true)));
            if trace.next() != Some(Event::Decision(take)) {
                return Some(left);
            }
            return if take == (op == "&&") {
                divergence(right, env, program, trace)
            } else {
                None
            };
        }
        Kind::Binary(_, left, right) => {
            if let Some(bad) = visit(left).or_else(|| visit(right)) {
                return Some(bad);
            }
        }
        Kind::Call(_, args) => {
            if let Some(bad) = args.iter().find_map(visit) {
                return Some(bad);
            }
        }
        Kind::Not(x) => {
            if let Some(bad) = visit(x) {
                return Some(bad);
            }
        }
        _ => return None,
    }
    let expected = match eval(expr) {
        Ok(engine::Value::Bool(b)) => u64::from(b),
        Ok(engine::Value::Number(n)) => n.try_into().ok()?,
        _ => return Some(expr),
    };
    (trace.next() != Some(Event::Result(expected))).then_some(expr)
}

const UNKNOWN: Failure = ("unsupported", "unsupported scalar instruction or operand");

pub(super) fn condition(cc: u8, a: u64, b: u64) -> Result<bool, Failure> {
    Ok(match cc {
        2 => a < b,
        3 => a >= b,
        4 => a == b,
        5 => a != b,
        6 => a <= b,
        7 => a > b,
        _ => return Err(UNKNOWN),
    })
}

pub(super) fn decode(
    code: &[u8],
    mut pc: usize,
    ebx: u32,
    trace: &mut Vec<Event>,
    budget: &mut impl Iterator<Item = usize>,
) -> Result<(usize, Option<u32>), Failure> {
    let mut stack = Vec::<u64>::new();
    let mut rax = None;
    let mut pending_result = false;
    for _ in budget {
        let bytes = code.get(pc..).ok_or(UNKNOWN)?;
        let imm = |n| -> Result<i32, Failure> {
            Ok(i32::from_le_bytes(
                bytes.get(n..n + 4).ok_or(UNKNOWN)?.try_into().unwrap(),
            ))
        };
        let target = |n: usize| {
            (pc + n + 4)
                .checked_add_signed(imm(n)? as isize)
                .ok_or(UNKNOWN)
        };
        pc += match bytes {
            [0x48, 0x81, 0xfb, _, _, _, _, 0x0f, cc @ 0x82..=0x87, ..] => {
                if condition(cc - 0x80, ebx.into(), imm(3)? as u64)? {
                    pc = target(9)?;
                    continue;
                }
                13
            }
            [0x53, ..] => {
                stack.push(ebx.into());
                1
            }
            [0xff, 0xb6, 0xf8, 0xff, 0xff, 0xff, ..] => {
                stack.push(*stack.first().ok_or(UNKNOWN)?);
                6
            }
            [0x48, 0xb8, ..] => {
                rax = Some(u64::from_le_bytes(
                    bytes.get(2..10).ok_or(UNKNOWN)?.try_into().unwrap(),
                ));
                10
            }
            [0x50, ..] => {
                let value = rax.ok_or(UNKNOWN)?;
                if pending_result {
                    trace.push(Event::Result(value));
                    pending_result = false;
                }
                stack.push(value);
                1
            }
            [0x59, 0x58, ..] => {
                let b = stack.pop().ok_or(UNKNOWN)?;
                let a = stack.pop().ok_or(UNKNOWN)?;
                let (value, size) = match &bytes[2..] {
                    [
                        0x48,
                        0x39,
                        0xc8,
                        0x0f,
                        cc @ 0x92..=0x97,
                        0xc0,
                        0x0f,
                        0xb6,
                        0xc0,
                        ..,
                    ] => (u64::from(condition(cc - 0x90, a, b)?), 9),
                    [0x48, op, reg, 0x0f, cc @ 0x82..=0x83, ..] => {
                        let (value, carry) = match (op, reg) {
                            (1, 0xc8) => a.overflowing_add(b),
                            (0x29, 0xc8) => a.overflowing_sub(b),
                            (0xf7, 0xe1) => a.overflowing_mul(b),
                            _ => return Err(UNKNOWN),
                        };
                        if carry == (*cc == 0x82) {
                            pc = target(7)?;
                            rax = Some(value);
                            continue;
                        }
                        (value, 9)
                    }
                    [
                        0x48,
                        0x85,
                        0xc9,
                        0x0f,
                        cc @ 0x82..=0x87,
                        _,
                        _,
                        _,
                        _,
                        0x31,
                        0xd2,
                        0x48,
                        0xf7,
                        0xf1,
                        rest @ ..,
                    ] => {
                        if condition(cc - 0x80, b, 0)? {
                            pc = target(7)?;
                            rax = Some(a);
                            continue;
                        }
                        if b == 0 {
                            return Err(("failed", "hardware divide fault"));
                        }
                        if rest.starts_with(&[0x48, 0x89, 0xd0]) {
                            (a % b, 17)
                        } else {
                            (a / b, 14)
                        }
                    }
                    _ => return Err(UNKNOWN),
                };
                pending_result = true;
                rax = Some(value);
                size + 2
            }
            [0x48, 0x3d, _, _, _, _, 0x0f, cc @ 0x82..=0x87, ..] => {
                if condition(cc - 0x80, rax.ok_or(UNKNOWN)?, imm(2)? as u64)? {
                    pc = target(8)?;
                    continue;
                }
                12
            }
            [0x58, 0x85, 0xc0, 0x0f, cc @ 0x82..=0x87, ..] => {
                rax = stack.pop();
                let jump = condition(cc - 0x80, rax.ok_or(UNKNOWN)? as u32 as u64, 0)?;
                trace.push(Event::Decision(!jump));
                if jump {
                    pc = target(5)?;
                    continue;
                }
                9
            }
            [0xe9, ..] => {
                pc = target(1)?;
                continue;
            }
            [0x58, ..] => {
                rax = stack.pop();
                rax.ok_or(UNKNOWN)?;
                1
            }
            [0x48, 0x89, 0xf4, ..] => {
                stack.clear();
                3
            }
            [0x48, 0x83, 0xc6, ..] if stack.is_empty() => {
                return Ok((pc, Some(rax.ok_or(UNKNOWN)? as u32)));
            }
            [0xbd, _, _, _, _, 0x89, 0xef, 0xb8, 60, 0, 0, 0, 0x0f, 5, ..] => {
                return Ok((pc, None));
            }
            _ => return Err(UNKNOWN),
        };
    }
    Err(("incomplete", "instruction budget exhausted"))
}
