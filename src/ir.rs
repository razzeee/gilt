use crate::syntax::{Expr, Function, Kind, Type};
use num_traits::ToPrimitive;
use std::ops::Range;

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
