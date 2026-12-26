use super::{
    branches::{IF_FALSE, JUMP, LABEL},
    expression,
};
use crate::{ir::TailCall, syntax::Function};

const STORE: u64 = 150;

pub(super) fn lower(
    function: &Function,
    step: TailCall<'_>,
    words: &mut Vec<u64>,
) -> Result<(), String> {
    let head = words.len() as u64;
    let base = head + 1;
    let recurse = head + 2;
    words.extend([LABEL, head]);
    expression(None, function, step.guard, words)?;
    if step.when {
        words.extend([IF_FALSE, base]);
    } else {
        words.extend([IF_FALSE, recurse, JUMP, base, LABEL, recurse]);
    }
    for arg in step.updates.iter() {
        expression(None, function, arg.value, words)?;
        if let Some(check) = &arg.check {
            words.extend(super::check(check));
        }
    }
    for slot in (0..step.updates.len()).rev() {
        words.extend([STORE, slot as u64]);
    }
    words.extend([JUMP, head, LABEL, base]);
    expression(None, function, step.base, words)
}
