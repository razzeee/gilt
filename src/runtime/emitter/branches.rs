use super::expression;
use crate::syntax::{Expr, Function, Kind, Type};

const READ: u64 = 30;
const LOAD: u64 = 31;
const COMPARE: u64 = 32;
const IF_FALSE: u64 = 33;
const JUMP: u64 = 34;
const LABEL: u64 = 35;

pub(super) fn parameters(function: &Function, words: &mut Vec<u64>) -> Result<(), String> {
    for (_, ty) in &function.params {
        let width = match ty {
            Type::Bool => 1,
            Type::U8 => 8,
            Type::U64 => 64,
            _ => {
                return Err(format!(
                    "direct: unsupported signature in {}",
                    function.name
                ));
            }
        };
        words.extend([READ, width]);
    }
    Ok(())
}

pub(super) fn lower(function: &Function, expr: &Expr, words: &mut Vec<u64>) -> Result<(), String> {
    let unsupported = || {
        format!(
            "direct: unsupported expression in {} at bytes {}..{}",
            function.name, expr.start, expr.end
        )
    };
    match &expr.kind {
        Kind::Name(name) => {
            let slot = function
                .params
                .iter()
                .position(|(n, _)| n == name)
                .ok_or_else(unsupported)?;
            words.extend([LOAD, slot as u64]);
        }
        Kind::Bool(value) => words.extend([12, u64::from(*value)]),
        Kind::Not(value) => {
            expression(function, value, words)?;
            words.extend([12, 0, COMPARE, 4]);
        }
        Kind::If(cond, yes, no) => select(function, cond, Some(yes), Some(no), words)?,
        Kind::Binary(op, left, right) if op == "||" => {
            select(function, left, None, Some(right), words)?
        }
        Kind::Binary(op, left, right) if op == "&&" => {
            select(function, left, Some(right), None, words)?
        }
        Kind::Binary(op, left, right) => {
            let condition = match op.as_str() {
                "<" => 2,
                ">=" => 3,
                "==" => 4,
                "!=" => 5,
                "<=" => 6,
                ">" => 7,
                _ => return Err(unsupported()),
            };
            expression(function, left, words)?;
            expression(function, right, words)?;
            words.extend([COMPARE, condition]);
        }
        _ => return Err(unsupported()),
    }
    Ok(())
}

fn select(
    function: &Function,
    cond: &Expr,
    yes: Option<&Expr>,
    no: Option<&Expr>,
    words: &mut Vec<u64>,
) -> Result<(), String> {
    expression(function, cond, words)?;
    let otherwise = words.len() as u64;
    let end = otherwise + 1;
    words.extend([IF_FALSE, otherwise]);
    if let Some(yes) = yes {
        expression(function, yes, words)?;
    } else {
        words.extend([12, 1]);
    }
    words.extend([JUMP, end, LABEL, otherwise]);
    if let Some(no) = no {
        expression(function, no, words)?;
    } else {
        words.extend([12, 0]);
    }
    words.extend([LABEL, end]);
    Ok(())
}
