use super::{Block, Expr, Step, parse};
use crate::{
    ir::{ByteFunction, ByteOp},
    syntax::Program,
};
use std::collections::BTreeMap;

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
    let entry = ByteFunction::lower(function).ok_or_else(|| {
        format!(
            "direct: expected a unary u8 function, found unsupported signature or expression in {}",
            function.name
        )
    })?;
    let args = match entry.body.op {
        ByteOp::Argument => [1, 0],
        ByteOp::Constant(n) => [2, u64::from(n)],
        ByteOp::Checked(..) => {
            return Err(format!(
                "direct: unsupported expression in {} at bytes {}..{}",
                entry.name, entry.body.span.start, entry.body.span.end
            ));
        }
    };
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

struct Emitter {
    args: [u64; 2],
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
