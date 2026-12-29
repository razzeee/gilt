use crate::syntax::{Arm, Expr, Function, Kind, Program, Type};
use num_traits::ToPrimitive;
use std::ops::Range;

pub(crate) fn width(ty: Type) -> Option<u64> {
    match ty {
        Type::Bool => Some(1),
        Type::U8 => Some(8),
        Type::U64 => Some(64),
        _ => None,
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Comparison {
    Equal,
    Unequal,
    Less,
    AtLeast,
    Greater,
    AtMost,
}

impl Comparison {
    pub fn parse(token: &str) -> Option<Self> {
        Some(match token {
            "==" => Self::Equal,
            "!=" => Self::Unequal,
            "<" => Self::Less,
            ">=" => Self::AtLeast,
            ">" => Self::Greater,
            "<=" => Self::AtMost,
            _ => return None,
        })
    }
}

pub(crate) enum Op<'a> {
    Constant(u64),
    Load(&'a str),
    Not(&'a Expr),
    Select(&'a Expr, Option<&'a Expr>, Option<&'a Expr>),
    Checked(Arithmetic, &'a Expr, &'a Expr),
    Compare(Comparison, &'a Expr, &'a Expr),
    Call { callee: &'a str, args: &'a [Expr] },
    Pack { tag: u64, payload: Option<&'a Expr> },
    Match(&'a Expr, &'a [Arm]),
}

pub(crate) struct Node<'a> {
    pub ty: Type,
    pub span: Range<usize>,
    pub op: Op<'a>,
}

impl<'a> Node<'a> {
    pub fn lower(expr: &'a Expr) -> Option<Self> {
        let ty = expr.ty?;
        let op = match &expr.kind {
            Kind::Record(_)
            | Kind::Field(..)
            | Kind::Neg(_)
            | Kind::Decimal(..)
            | Kind::String(_)
            | Kind::Slice(..)
            | Kind::Convert(..) => return None,
            Kind::Bool(v) => Op::Constant(u64::from(*v)),
            Kind::Number(n) => Op::Constant(n.to_u64()?),
            Kind::Name(name) => Op::Load(name),
            Kind::If(test, yes, no) => Op::Select(test, Some(yes), Some(no)),
            Kind::Not(value) => Op::Not(value),
            Kind::Binary(token, a, b) => match token.as_str() {
                "&&" => Op::Select(a, Some(b), None),
                "||" => Op::Select(a, None, Some(b)),
                _ => {
                    if let Some(cmp) = Comparison::parse(token) {
                        Op::Compare(cmp, a, b)
                    } else {
                        Op::Checked(Arithmetic::parse(token)?, a, b)
                    }
                }
            },
            Kind::Call(callee, args) => Op::Call { callee, args },
            Kind::Construct(case, payload) => Op::Pack {
                tag: case.tag() as u64,
                payload: payload.as_deref(),
            },
            Kind::Match(input, arms) => Op::Match(input, arms),
        };
        Some(Self {
            ty,
            span: expr.start..expr.end,
            op,
        })
    }
}

pub(crate) fn entry(program: &Program, callee: &str) -> Option<usize> {
    program.functions.iter().position(|f| f.name == callee)
}

pub(crate) enum Check {
    Assertion,
    Byte,
    Decrease(usize),
}

pub(crate) struct Operand<T> {
    pub value: T,
    pub at: usize,
    pub check: Option<Check>,
}

pub(crate) struct TailCall<'a> {
    pub guard: &'a Expr,
    pub when: bool,
    pub base: &'a Expr,
    pub updates: Vec<Operand<&'a Expr>>,
}

pub(crate) fn tail(function: &Function) -> Option<TailCall<'_>> {
    let step = crate::engine::tail(function)?;
    let updates = step
        .args
        .iter()
        .enumerate()
        .map(|(slot, arg)| Operand {
            value: arg,
            at: arg.start,
            check: (slot == step.measure).then_some(Check::Decrease(slot)),
        })
        .collect();
    Some(TailCall {
        guard: step.guard,
        when: step.when,
        base: step.base,
        updates,
    })
}

pub struct ByteFunction<'a> {
    pub name: &'a str,
    pub body: ByteExpr,
}

pub struct ByteExpr {
    pub span: Range<usize>,
    pub op: ByteOp,
}

pub enum ByteOp {
    Argument,
    Constant(u8),
    Checked(Arithmetic, Box<ByteExpr>, Box<ByteExpr>),
}

#[derive(Clone, Copy)]
pub enum Arithmetic {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
}

impl Arithmetic {
    pub fn parse(op: &str) -> Option<Self> {
        Some(match op {
            "+" => Self::Add,
            "-" => Self::Subtract,
            "*" => Self::Multiply,
            "/" => Self::Divide,
            "%" => Self::Remainder,
            _ => return None,
        })
    }
}

impl<'a> ByteFunction<'a> {
    pub fn lower(function: &'a Function) -> Option<Self> {
        let [(argument, Type::U8)] = function.params.as_slice() else {
            return None;
        };
        if function.returns != Type::U8 {
            return None;
        }
        Some(Self {
            name: &function.name,
            body: ByteExpr::lower(&function.body, argument)?,
        })
    }
}

impl ByteExpr {
    pub(crate) fn lower(expr: &Expr, argument: &str) -> Option<Self> {
        if expr.ty != Some(Type::U8) {
            return None;
        }
        let op = match &expr.kind {
            Kind::Name(name) if name == argument => ByteOp::Argument,
            Kind::Number(n) => ByteOp::Constant(n.to_u8()?),
            Kind::Binary(op, left, right) => ByteOp::Checked(
                Arithmetic::parse(op)?,
                Box::new(Self::lower(left, argument)?),
                Box::new(Self::lower(right, argument)?),
            ),
            _ => return None,
        };
        Some(Self {
            span: expr.start..expr.end,
            op,
        })
    }
}
