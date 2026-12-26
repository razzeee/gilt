use super::{
    branches::{IF_FALSE, JUMP, LABEL},
    expression,
};
use crate::{engine::Tail, syntax::Function};

const STORE: u64 = 150;
const CHECK_DECREASE: u64 = 151;

pub(super) fn lower(
    function: &Function,
    step: Tail<'_>,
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
    for (slot, arg) in step.args.iter().enumerate() {
        expression(None, function, arg, words)?;
        if slot == step.measure {
            words.extend([CHECK_DECREASE, slot as u64]);
        }
    }
    for slot in (0..step.args.len()).rev() {
        words.extend([STORE, slot as u64]);
    }
    words.extend([JUMP, head, LABEL, base]);
    expression(None, function, step.base, words)
}
