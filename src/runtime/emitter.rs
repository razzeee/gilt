use super::{Block, Expr, Step, parse};
use crate::{
    ir::Arithmetic,
    syntax::{self, Function, Kind, Program, Type},
};
use num_traits::ToPrimitive;
use std::collections::BTreeMap;
mod branches;

pub fn direct(program: &Program) -> Result<Vec<u8>, String> {
    let [function] = program.functions.as_slice() else {
        return Err("direct requires one entry function".into());
    };
    if !function.requires.is_empty() {
        return Err(format!(
            "direct: unsupported requires clause in {}",
            function.name
        ));
    }
    let args = operations(function)?;
    let emitter = parse(include_str!("../../bootstrap/elf.gilt"))
        .map_err(|d| format!("elf.gilt at {}: {}", d.start, d.message))?;
    let mut machine = Emitter {
        args,
        vars: BTreeMap::new(),
        bytes: Vec::new(),
    };
    machine
        .run(&emitter)
        .map_err(|at| format!("elf.gilt: emission failed at byte {at}"))?;
    Ok(machine.bytes)
}

fn unary_integer(function: &Function) -> bool {
    matches!(function.params.as_slice(), [(_, ty @ (Type::U8 | Type::U64))] if *ty == function.returns)
}

fn operations(function: &Function) -> Result<Vec<u64>, String> {
    if function.params.is_empty() || !matches!(function.returns, Type::Bool | Type::U8 | Type::U64)
    {
        return Err(format!(
            "direct: unsupported signature in {}",
            function.name
        ));
    }
    let wide =
        function.returns == Type::U64 || function.params.iter().any(|(_, ty)| *ty == Type::U64);
    let width = if wide { 64 } else { 8 };
    let mut words = vec![10, width, 0];
    if !unary_integer(function) {
        branches::parameters(function, &mut words)?;
    }
    expression(function, &function.body, &mut words)?;
    words[2] = ((words.len() - 3) / 2) as u64;
    match words.as_slice() {
        [10, 8, 1, 11, 0] => Ok(vec![1, 0]),
        [10, 8, 1, 12, value] => Ok(vec![2, *value]),
        _ => Ok(words),
    }
}

fn expression(
    function: &Function,
    expr: &syntax::Expr,
    words: &mut Vec<u64>,
) -> Result<(), String> {
    let unsupported = || {
        format!(
            "direct: unsupported expression in {} at bytes {}..{}",
            function.name, expr.start, expr.end
        )
    };
    let instruction = match &expr.kind {
        Kind::Name(name) if unary_integer(function) && name == &function.params[0].0 => [11, 0],
        Kind::Number(n) => [12, n.to_u64().ok_or_else(unsupported)?],
        Kind::Binary(op, left, right) if matches!(expr.ty, Some(Type::U8 | Type::U64)) => {
            let opcode = match Arithmetic::parse(op).ok_or_else(unsupported)? {
                Arithmetic::Add => 13,
                Arithmetic::Subtract => 14,
                Arithmetic::Multiply => 15,
                Arithmetic::Divide => 16,
                Arithmetic::Remainder => 17,
            };
            expression(function, left, words)?;
            expression(function, right, words)?;
            [opcode, if expr.ty == Some(Type::U8) { 8 } else { 64 }]
        }
        _ => return branches::lower(function, expr, words),
    };
    words.extend(instruction);
    Ok(())
}

struct Emitter {
    args: Vec<u64>,
    vars: BTreeMap<String, Vec<u64>>,
    bytes: Vec<u8>,
}

impl Emitter {
    fn value(&self, expr: &Expr) -> Option<u64> {
        match expr {
            Expr::Number(n) => Some(*n),
            Expr::Var(name) => self.vars.get(name)?.first().copied(),
            Expr::Index(name, index, _) => self
                .vars
                .get(name)?
                .get(usize::try_from(self.value(index)?).ok()?)
                .copied(),
            Expr::Call(op, index, _) if op == "arg" => self
                .args
                .get(self.value(index)?.checked_sub(1)? as usize)
                .copied(),
            Expr::Binary(op, lhs, rhs) => {
                let a = self.value(lhs)?;
                let b = self.value(rhs)?;
                match op.as_str() {
                    "+" => a.checked_add(b),
                    "-" => a.checked_sub(b),
                    "*" => a.checked_mul(b),
                    "/" => a.checked_div(b),
                    "%" => a.checked_rem(b),
                    "==" => Some(u64::from(a == b)),
                    "!=" => Some(u64::from(a != b)),
                    "<" => Some(u64::from(a < b)),
                    ">" => Some(u64::from(a > b)),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn run(&mut self, block: &Block) -> Result<(), usize> {
        for &(at, ref step) in &block.steps {
            let eval = |expr| self.value(expr).ok_or(at);
            match step {
                Step::Init(name, expr) => {
                    self.vars.insert(name.clone(), vec![eval(expr)?]);
                }
                Step::Array(name, len, false) => {
                    self.vars.insert(name.clone(), vec![0; *len]);
                }
                Step::Assign(dst, expr, false) => {
                    let (name, index) = match dst {
                        Expr::Var(name) => (name, 0),
                        Expr::Index(name, index, _) => {
                            (name, usize::try_from(eval(index)?).map_err(|_| at)?)
                        }
                        _ => return Err(at),
                    };
                    let value = eval(expr)?;
                    *self
                        .vars
                        .get_mut(name)
                        .and_then(|v| v.get_mut(index))
                        .ok_or(at)? = value;
                }
                Step::Assert(expr) if eval(expr)? != 0 => {}
                Step::EmitByte(expr) => self.bytes.push(u8::try_from(eval(expr)?).map_err(|_| at)?),
                Step::If(cond, yes, no) => {
                    if eval(cond)? != 0 {
                        self.run(yes)?;
                    } else if let Some(no) = no {
                        self.run(no)?;
                    }
                }
                Step::Loop(cond, _, _, body) => {
                    while self.value(cond).ok_or(at)? != 0 {
                        self.run(body)?;
                    }
                }
                _ => return Err(at),
            }
        }
        Ok(())
    }
}
