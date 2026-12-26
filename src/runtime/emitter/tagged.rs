use super::{
    branches::{IF_FALSE, JUMP, LABEL},
    calls::{READ, Scope},
};
use crate::syntax::{Case, Expr, Function, Kind, Type};

pub(super) const MODE: u64 = 100;
const DUPLICATE: u64 = 101;
const STORE: u64 = 102;
pub(super) const LOCAL: u64 = 103;
pub(super) const CALL: u64 = 104;
pub(super) const RETURN: u64 = 105;

pub(super) fn signature(function: &Function) -> bool {
    function.returns.cases().is_some() || function.params.iter().any(|(_, ty)| ty.cases().is_some())
}

pub(super) fn slots(ty: Type) -> u64 {
    1 + u64::from(ty.cases().is_some())
}

pub(super) fn read(cases: [(Case, Option<Type>); 2], words: &mut Vec<u64>) {
    let width = |ty| match ty {
        None => 0,
        Some(Type::Bool) => 1,
        Some(Type::U8) => 8,
        Some(Type::U64) => 64,
        _ => unreachable!(),
    };
    let zero = words.len() as u64;
    let end = zero + 1;
    words.extend([READ, 1, DUPLICATE, 0, IF_FALSE, zero]);
    words.extend([READ, width(cases[1].1), JUMP, end, LABEL, zero]);
    words.extend([READ, width(cases[0].1), LABEL, end]);
}

pub(super) fn expression(
    scope: Scope<'_>,
    function: &Function,
    expr: &Expr,
    words: &mut Vec<u64>,
) -> Result<(), String> {
    match &expr.kind {
        Kind::Construct(case, payload) => {
            words.extend([12, case.tag() as u64]);
            if let Some(value) = payload {
                super::expression(Some(scope), function, value, words)?;
            } else {
                words.extend([12, 0]);
            }
        }
        Kind::Match(input, arms) => {
            super::expression(Some(scope), function, input, words)?;
            let zero = words.len() as u64;
            let end = zero + 1;
            words.extend([STORE, scope.bindings.len() as u64, IF_FALSE, zero]);
            for tag in [1, 0] {
                let arm = &arms[tag];
                let mut bindings = scope.bindings.to_vec();
                bindings.push(arm.binding.as_deref());
                let inner = Scope {
                    bindings: &bindings,
                    ..scope
                };
                super::expression(Some(inner), function, &arm.body, words)?;
                if tag == 1 {
                    words.extend([JUMP, end, LABEL, zero]);
                }
            }
            words.extend([LABEL, end]);
        }
        _ => unreachable!(),
    }
    Ok(())
}
