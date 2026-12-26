use super::{Block, Expr, Step, parse};
use crate::{
    ir::{ByteFunction, ByteOp},
    syntax::Program,
};
use std::collections::BTreeMap;

mod cache;
mod calls;

const ELF: &str = include_str!("../../bootstrap/elf.gilt");

pub fn direct(program: &Program) -> Result<Vec<u8>, String> {
    let args = match program.functions.as_slice() {
        [function] if function.requires.is_empty() => {
            match ByteFunction::lower(function).map(|f| f.body.op) {
                Some(ByteOp::Argument) => vec![1, 0],
                Some(ByteOp::Constant(n)) => vec![2, u64::from(n)],
                _ => calls::operations(program)?,
            }
        }
        _ => calls::operations(program)?,
    };
    let emitter = parse(ELF).map_err(|d| format!("elf.gilt at {}: {}", d.start, d.message))?;
    let mut machine = Emitter {
        args,
        vars: BTreeMap::new(),
        bytes: Vec::new(),
    };
    let _emission = crate::profile::span("native.direct_emit");
    machine
        .run(&emitter)
        .map_err(|at| format!("elf.gilt: emission failed at byte {at}"))?;
    Ok(machine.bytes)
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
                Step::Loop(Expr::Binary(op, lhs, _), _, _, body)
                    if op == "<"
                        && matches!(lhs.as_ref(), Expr::Var(name) if name == "cursor")
                        && self.emit_functions(body)? => {}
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
