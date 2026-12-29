use super::{Block, Expr, Step, parse_program};
use crate::{
    ir::{self, Arithmetic, Node, Op},
    syntax::{self, Function, Program, Type},
};
use std::collections::BTreeMap;

mod branches;
mod cache;
mod calls;
mod imperative;
mod integers;
mod tagged;
mod tail;

pub use imperative::direct_runtime;

const ELF: &str = include_str!("../../bootstrap/elf.gilt");
pub const DIRECT_ABI: &str = "x86_64-linux";

pub fn direct(program: &Program) -> Result<Vec<u8>, String> {
    if !program.integer_sites.is_empty() || program.first_conversion.is_some() {
        return integers::emit(program);
    }
    let args = match program.functions.as_slice() {
        functions if functions.iter().any(tagged::signature) => calls::operations(program)?,
        [function]
            if !function.params.is_empty()
                && (function.requires.is_empty()
                    || (function.params.iter().all(|(_, ty)| *ty == Type::U64)
                        && matches!(function.returns, Type::U64 | Type::Bool)
                        && function.decreases.is_none())) =>
        {
            let words = operations(function)?;
            match words.as_slice() {
                [10, 8, 1, 11, 0] => vec![1, 0],
                [10, 8, 1, 12, value] => vec![2, *value],
                _ => words,
            }
        }
        _ => calls::operations(program)?,
    };
    emit(args, Some(program))
}

pub fn darwin_x86_64(function: &Function) -> Result<Vec<u8>, String> {
    let mut args = operations(function)?;
    args[0] = 20;
    emit(args, None)
}

fn emit(args: Vec<u64>, program: Option<&Program>) -> Result<Vec<u8>, String> {
    let emitter =
        parse_program(ELF, true).map_err(|d| format!("elf.gilt at {}: {}", d.start, d.message))?;
    let mut machine = Emitter {
        program,
        args,
        vars: BTreeMap::new(),
        bytes: Vec::new(),
    };
    let _emission = crate::profile::span("native.direct_emit");
    machine.run(&emitter).map_err(|error| match error {
        EmitError::At(at) => format!("elf.gilt: emission failed at byte {at}"),
        EmitError::Message(message) => format!("elf.gilt: {message}"),
    })?;
    Ok(machine.bytes)
}

fn unary_integer(function: &Function) -> bool {
    function.decreases.is_none()
        && matches!(function.params.as_slice(), [(_, ty @ (Type::U8 | Type::U64))] if *ty == function.returns)
}

fn operations(function: &Function) -> Result<Vec<u64>, String> {
    if !matches!(function.returns, Type::Bool | Type::U8 | Type::U64) {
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
    for requirement in &function.requires {
        expression(None, function, requirement, &mut words)?;
        words.extend([branches::CHECK_ENTRY, 0]);
    }
    if let Some(step) = ir::tail(function) {
        tail::lower(function, step, &mut words)?;
    } else {
        expression(None, function, &function.body, &mut words)?;
    }
    words[2] = ((words.len() - 3) / 2) as u64;
    Ok(words)
}

fn check(check: &ir::Check) -> [u64; 2] {
    match check {
        ir::Check::Decrease(slot) => [151, *slot as u64],
        ir::Check::Assertion => [203, 0],
        ir::Check::Byte => [211, 0],
    }
}

fn arithmetic(op: Arithmetic) -> u64 {
    match op {
        Arithmetic::Add => 13,
        Arithmetic::Subtract => 14,
        Arithmetic::Multiply => 15,
        Arithmetic::Divide => 16,
        Arithmetic::Remainder => 17,
    }
}

fn expression(
    program: Option<calls::Scope<'_>>,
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
    let node = Node::lower(expr).ok_or_else(unsupported)?;
    if let Some(program) = program
        && matches!(
            node.op,
            Op::Load(_) | Op::Call { .. } | Op::Constant(_) | Op::Pack { .. } | Op::Match(..)
        )
    {
        return calls::expression(program, function, node, words);
    }
    let instruction = match node.op {
        Op::Load(name) if unary_integer(function) && name == function.params[0].0 => [11, 0],
        Op::Constant(n) => [12, n],
        Op::Checked(op, left, right) if matches!(node.ty, Type::U8 | Type::U64) => {
            expression(program, function, left, words)?;
            expression(program, function, right, words)?;
            [arithmetic(op), ir::width(node.ty).ok_or_else(unsupported)?]
        }
        _ => return branches::lower(program, function, node, words),
    };
    words.extend(instruction);
    Ok(())
}

struct Emitter<'a> {
    program: Option<&'a Program>,
    args: Vec<u64>,
    vars: BTreeMap<String, Vec<u64>>,
    bytes: Vec<u8>,
}

enum EmitError {
    At(usize),
    Message(String),
}

impl From<usize> for EmitError {
    fn from(at: usize) -> Self {
        Self::At(at)
    }
}

impl Emitter<'_> {
    fn grow(table: &mut Vec<u64>, index: usize) -> Result<(), EmitError> {
        if index >= table.len() {
            let exhausted = || EmitError::Message("table storage exhausted".into());
            let len = index.checked_add(1).ok_or_else(exhausted)?;
            table
                .try_reserve(len - table.len())
                .map_err(|_| exhausted())?;
            table.resize(len, 0);
        }
        Ok(())
    }

    fn value(&self, expr: &Expr) -> Option<u64> {
        match expr {
            Expr::Number(n) => Some(*n),
            Expr::Var(name) => self.vars.get(name)?.first().copied(),
            Expr::Index(name, index, len) => {
                let i = usize::try_from(self.value(index)?).ok()?;
                let table = self.vars.get(name)?;
                (i < *len).then(|| table.get(i).copied().unwrap_or(0))
            }
            Expr::Arg(index, _) => self
                .args
                .get(self.value(index)?.checked_sub(1)? as usize)
                .copied(),
            Expr::Binary(op, lhs, rhs, _) => {
                let a = self.value(lhs)?;
                match op.as_str() {
                    "&&" => return Some(u64::from(a != 0 && self.value(rhs)? != 0)),
                    "||" => return Some(u64::from(a != 0 || self.value(rhs)? != 0)),
                    _ => {}
                }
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
                    "<=" => Some(u64::from(a <= b)),
                    ">" => Some(u64::from(a > b)),
                    ">=" => Some(u64::from(a >= b)),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn run(&mut self, block: &Block) -> Result<(), EmitError> {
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
                    let (name, index, len) = match dst {
                        Expr::Var(name) => (name, 0, 1),
                        Expr::Index(name, index, len) => {
                            (name, usize::try_from(eval(index)?).map_err(|_| at)?, *len)
                        }
                        _ => return Err(at.into()),
                    };
                    if index >= len {
                        return Err(at.into());
                    }
                    let value = eval(expr)?;
                    let table = self.vars.get_mut(name).ok_or(at)?;
                    Self::grow(table, index)?;
                    table[index] = value;
                }
                Step::Assert(expr) if eval(expr)? != 0 => {}
                Step::Text(message, super::Output::Print) => {
                    return Err(EmitError::Message(message.clone()));
                }
                Step::EmitByte(expr) => self.bytes.push(u8::try_from(eval(expr)?).map_err(|_| at)?),
                Step::If(cond, yes, no) => {
                    if eval(cond)? != 0 {
                        self.run(yes)?;
                    } else if let Some(no) = no {
                        self.run(no)?;
                    }
                }
                Step::Loop(Expr::Binary(op, lhs, _, _), _, _, body)
                    if op == "<"
                        && matches!(lhs.as_ref(), Expr::Var(name) if name == "cursor")
                        && self.emit_functions(body)? => {}
                Step::Loop(cond, _, _, body) => {
                    while self.value(cond).ok_or(at)? != 0 {
                        self.run(body)?;
                    }
                }
                _ => return Err(at.into()),
            }
        }
        Ok(())
    }
}
