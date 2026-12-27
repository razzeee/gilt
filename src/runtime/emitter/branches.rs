use super::expression;
use crate::{
    ir::{self, Comparison, Node, Op},
    syntax::{Expr, Function},
};

const READ: u64 = 30;
pub(super) const LOAD: u64 = 31;
pub(super) const COMPARE: u64 = 32;
pub(super) const IF_FALSE: u64 = 33;
pub(super) const JUMP: u64 = 34;
pub(super) const LABEL: u64 = 35;
pub(super) const CHECK_ENTRY: u64 = 36;

pub(super) fn local_label(opcode: u64) -> bool {
    matches!(opcode, IF_FALSE | JUMP | LABEL)
}

pub(super) fn parameters(function: &Function, words: &mut Vec<u64>) -> Result<(), String> {
    for (_, ty) in &function.params {
        let width = ir::width(*ty)
            .ok_or_else(|| format!("direct: unsupported signature in {}", function.name))?;
        words.extend([READ, width]);
    }
    Ok(())
}

pub(super) fn comparison(cmp: Comparison) -> u64 {
    match cmp {
        Comparison::Less => 2,
        Comparison::AtLeast => 3,
        Comparison::Equal => 4,
        Comparison::Unequal => 5,
        Comparison::AtMost => 6,
        Comparison::Greater => 7,
    }
}

pub(super) fn lower(
    program: Option<super::calls::Scope<'_>>,
    function: &Function,
    expr: Node<'_>,
    words: &mut Vec<u64>,
) -> Result<(), String> {
    let unsupported = || {
        format!(
            "direct: unsupported expression in {} at bytes {}..{}",
            function.name, expr.span.start, expr.span.end
        )
    };
    match expr.op {
        Op::Load(name) => {
            let slot = function
                .params
                .iter()
                .position(|(n, _)| n == name)
                .ok_or_else(unsupported)?;
            words.extend([LOAD, slot as u64]);
        }
        Op::Not(value) => {
            expression(program, function, value, words)?;
            words.extend([12, 0, COMPARE, 4]);
        }
        Op::Select(cond, yes, no) => select(program, function, cond, yes, no, words)?,
        Op::Compare(op, left, right) => {
            let condition = comparison(op);
            expression(program, function, left, words)?;
            expression(program, function, right, words)?;
            words.extend([COMPARE, condition]);
        }
        _ => return Err(unsupported()),
    }
    Ok(())
}

fn select(
    program: Option<super::calls::Scope<'_>>,
    function: &Function,
    cond: &Expr,
    yes: Option<&Expr>,
    no: Option<&Expr>,
    words: &mut Vec<u64>,
) -> Result<(), String> {
    expression(program, function, cond, words)?;
    let otherwise = words.len() as u64;
    let end = otherwise + 1;
    words.extend([IF_FALSE, otherwise]);
    if let Some(yes) = yes {
        expression(program, function, yes, words)?;
    } else {
        words.extend([12, 1]);
    }
    words.extend([JUMP, end, LABEL, otherwise]);
    if let Some(no) = no {
        expression(program, function, no, words)?;
    } else {
        words.extend([12, 0]);
    }
    words.extend([LABEL, end]);
    Ok(())
}
