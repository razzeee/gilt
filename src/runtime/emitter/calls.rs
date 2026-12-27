use super::tagged;
use crate::{
    ir::{self, Comparison, Node, Op},
    syntax::{Function, Program, Type},
};

pub(super) const DISPATCH: u64 = 51;
pub(super) const READ: u64 = 52;
const BEGIN: u64 = 53;
const LOAD: u64 = 54;
const CONSTANT: u64 = 55;
const CALL: u64 = 56;
const RETURN: u64 = 57;
const REQUIRE: u64 = 58;

#[derive(Clone, Copy)]
pub(super) struct Scope<'a> {
    pub program: &'a Program,
    pub bindings: &'a [Option<&'a str>],
}

pub(super) fn operations(program: &Program) -> Result<Vec<u64>, String> {
    if !(1..=256).contains(&program.functions.len()) {
        return Err("direct requires between 1 and 256 entry functions".into());
    }
    let wide_or_tagged = program.functions.iter().any(tagged::signature)
        || (program.functions.len() > 1
            && program.functions.iter().all(|f| {
                !f.params.is_empty()
                    && f.params.iter().all(|(_, ty)| *ty == Type::U64)
                    && matches!(f.returns, Type::Bool | Type::U64)
            }));
    let scope = Some(Scope {
        program,
        bindings: &[],
    });
    let mut words = vec![
        if wide_or_tagged { tagged::MODE } else { 50 },
        program.functions.len() as u64,
        0,
    ];
    for (index, function) in program.functions.iter().enumerate() {
        let unsupported = || format!("direct: unsupported signature in {}", function.name);
        let slots = function
            .params
            .iter()
            .map(|(_, ty)| tagged::slots(*ty))
            .sum::<u64>();
        if (!wide_or_tagged && !matches!(function.returns, Type::Bool | Type::U8))
            || function.decreases.is_some()
            || slots > 8191
        {
            return Err(unsupported());
        }
        words.extend([DISPATCH, index as u64]);
        for (_, ty) in &function.params {
            if let Some(cases) = ty.cases() {
                tagged::read(cases, &mut words);
                continue;
            }
            words.extend([
                READ,
                match ty {
                    Type::Bool => 1,
                    Type::U8 => 8,
                    Type::U64 if wide_or_tagged => 64,
                    _ => return Err(unsupported()),
                },
            ]);
        }
        words.extend([BEGIN, index as u64]);
        for condition in &function.requires {
            let Some(Node {
                op: Op::Compare(op, left, right),
                ..
            }) = Node::lower(condition)
            else {
                return Err(format!(
                    "direct: unsupported requires clause in {} at bytes {}..{}",
                    function.name, condition.start, condition.end
                ));
            };
            let comparison = match op {
                Comparison::Equal => 0,
                Comparison::Unequal => 1,
                Comparison::Less => 2,
                Comparison::AtLeast => 3,
                Comparison::Greater => 4,
                Comparison::AtMost => 5,
            };
            super::expression(scope, function, left, &mut words)?;
            super::expression(scope, function, right, &mut words)?;
            words.extend([REQUIRE, comparison]);
        }
        super::expression(scope, function, &function.body, &mut words)?;
        words.extend([
            if function.returns.cases().is_some() {
                tagged::RETURN
            } else {
                RETURN
            },
            slots,
        ]);
    }
    words[2] = ((words.len() - 3) / 2) as u64;
    Ok(words)
}

pub(super) fn expression(
    scope: Scope<'_>,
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
    let instruction = match expr.op {
        Op::Match(..) | Op::Pack { .. } => {
            return tagged::expression(scope, function, expr.op, words);
        }
        Op::Load(name) => {
            if let Some(slot) = scope
                .bindings
                .iter()
                .position(|binding| *binding == Some(name))
            {
                [tagged::LOCAL, slot as u64]
            } else {
                let index = function
                    .params
                    .iter()
                    .position(|(param, _)| param == name)
                    .ok_or_else(unsupported)?;
                let slot = function.params[index + 1..]
                    .iter()
                    .map(|(_, ty)| tagged::slots(*ty))
                    .sum::<u64>();
                if function.params[index].1.cases().is_some() {
                    words.extend([LOAD, slot + 1]);
                }
                [LOAD, slot]
            }
        }
        Op::Constant(n) if words[0] == tagged::MODE && expr.ty != Type::Bool => [12, n],
        Op::Constant(n) if n <= 255 => [CONSTANT, n],
        Op::Call { callee, args } => {
            let target = ir::entry(scope.program, callee).ok_or_else(unsupported)?;
            for arg in args {
                super::expression(Some(scope), function, arg, words)?;
            }
            [
                if expr.ty.cases().is_some() {
                    tagged::CALL
                } else {
                    CALL
                },
                target as u64,
            ]
        }
        _ => return Err(unsupported()),
    };
    words.extend(instruction);
    Ok(())
}
