use crate::syntax::{Expr, Function, Kind, Program, Type};
use num_traits::ToPrimitive;

pub(super) const DISPATCH: u64 = 51;
const READ: u64 = 52;
const BEGIN: u64 = 53;
const LOAD: u64 = 54;
const CONSTANT: u64 = 55;
const CALL: u64 = 56;
const RETURN: u64 = 57;
const REQUIRE: u64 = 58;

pub(super) fn operations(program: &Program) -> Result<Vec<u64>, String> {
    if !(1..=256).contains(&program.functions.len()) {
        return Err("direct requires between 1 and 256 entry functions".into());
    }
    let mut words = vec![50, program.functions.len() as u64, 0];
    for (index, function) in program.functions.iter().enumerate() {
        let unsupported = || format!("direct: unsupported signature in {}", function.name);
        if !matches!(function.returns, Type::Bool | Type::U8)
            || function.decreases.is_some()
            || function.params.len() > 8191
        {
            return Err(unsupported());
        }
        words.extend([DISPATCH, index as u64]);
        for (_, ty) in &function.params {
            words.extend([
                READ,
                match ty {
                    Type::Bool => 1,
                    Type::U8 => 8,
                    _ => return Err(unsupported()),
                },
            ]);
        }
        words.extend([BEGIN, index as u64]);
        for condition in &function.requires {
            let Kind::Binary(op, left, right) = &condition.kind else {
                return Err(format!(
                    "direct: unsupported requires clause in {}",
                    function.name
                ));
            };
            let comparison = match op.as_str() {
                "==" => 0,
                "!=" => 1,
                "<" => 2,
                ">=" => 3,
                ">" => 4,
                "<=" => 5,
                _ => {
                    return Err(format!(
                        "direct: unsupported requires clause in {}",
                        function.name
                    ));
                }
            };
            super::expression(Some(program), function, left, &mut words)?;
            super::expression(Some(program), function, right, &mut words)?;
            words.extend([REQUIRE, comparison]);
        }
        super::expression(Some(program), function, &function.body, &mut words)?;
        words.extend([RETURN, function.params.len() as u64]);
    }
    words[2] = ((words.len() - 3) / 2) as u64;
    Ok(words)
}

pub(super) fn expression(
    program: &Program,
    function: &Function,
    expr: &Expr,
    words: &mut Vec<u64>,
) -> Result<(), String> {
    let unsupported = || {
        format!(
            "direct: unsupported expression in {} at bytes {}..{}",
            function.name, expr.start, expr.end
        )
    };
    let instruction = match &expr.kind {
        Kind::Name(name) => {
            let slot = function
                .params
                .iter()
                .rev()
                .position(|(param, _)| param == name)
                .ok_or_else(unsupported)?;
            [LOAD, slot as u64]
        }
        Kind::Number(n) => [CONSTANT, n.to_u8().ok_or_else(unsupported)?.into()],
        Kind::Bool(value) => [CONSTANT, u64::from(*value)],
        Kind::Call(name, args) => {
            let target = program
                .functions
                .iter()
                .position(|f| &f.name == name)
                .ok_or_else(unsupported)?;
            for arg in args {
                super::expression(Some(program), function, arg, words)?;
            }
            [CALL, target as u64]
        }
        _ => return Err(unsupported()),
    };
    words.extend(instruction);
    Ok(())
}
