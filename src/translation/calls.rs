use super::{
    Failure, INVALID, MAX_OPS, Op, block, branch, check_entry, configure, destination, runner,
    syntax,
};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const TARGET: Failure = ("unsupported", "unresolved or cyclic scalar call target");
const DISPATCH: Failure = ("unsupported", "invalid scalar entry dispatch or call frame");
const PROLOGUE: &[u8] = &[0x55, 0x48, 0x89, 0xe5, 0x48, 0x81, 0xec, 0, 0, 0, 0];
const RETURN: &[u8] = &[0x58, 0x41, 0xb8, 2, 0, 0, 0, 0xc9, 0xc2];

pub(in crate::translation) const OUTPUT_TAG: &[u8] = &[
    0x41, 0x83, 0xf8, 2, 0x0f, 0x84, 15, 0, 0, 0, 0x48, 0x83, 0xee, 2, 0x41, 0x80, 0xc0, 48, 0x44,
    0x88, 6, 0xc6, 0x46, 1, 32,
];

#[derive(Clone, Copy)]
struct Entry {
    target: usize,
    end: usize,
    arity: usize,
}

pub(super) struct Image<'a> {
    code: &'a [u8],
    trap: usize,
    entries: Vec<Entry>,
    active: Vec<usize>,
}

impl<'a> Image<'a> {
    fn decode(program: &syntax::Program, code: &'a [u8]) -> Result<Self, Failure> {
        let (body, read, trap) = runner(code, OUTPUT_TAG)?;
        if !body.starts_with(&[
            0x48, 0x89, 0xe6, 0x31, 0xff, 0xba, 1, 0, 0, 0, 0x31, 0xed, 0xe8,
        ]) {
            return Err(DISPATCH);
        }
        branch(body, 13, read)?;
        let mut pc = 17;
        let mut entries = Vec::new();
        for (index, f) in program.functions.iter().enumerate() {
            if body.get(pc..pc + 3) != Some(&[0x48, 0x81, 0xfb])
                || body.get(pc + 3..pc + 7) != Some(&(index as u32).to_le_bytes())
                || body.get(pc + 7..pc + 9) != Some(&[0x0f, 0x85])
                || body.get(pc + 13..pc + 18) != Some(&[0xbd, 4, 0, 0, 0])
            {
                return Err(DISPATCH);
            }
            let next = destination(body, pc + 9)?;
            pc += 18;
            let arity = f.params.len();
            for _ in 0..arity {
                if body.get(pc) != Some(&0xe8) || body.get(pc + 5) != Some(&0x53) {
                    return Err(DISPATCH);
                }
                branch(body, pc + 1, read)?;
                pc += 6;
            }
            let target = pc + 10;
            if body.get(pc) != Some(&0xe8) || body.get(pc + 5) != Some(&0xe9) {
                return Err(DISPATCH);
            }
            branch(body, pc + 1, target)?;
            branch(body, pc + 6, body.len())?;
            let frame = body.get(target..next).ok_or(DISPATCH)?;
            let computation = frame
                .strip_prefix(PROLOGUE)
                .and_then(|x| x.strip_suffix(&((arity * 8) as u16).to_le_bytes()))
                .and_then(|x| x.strip_suffix(RETURN))
                .ok_or(DISPATCH)?;
            entries.push(Entry {
                target,
                end: target + PROLOGUE.len() + computation.len(),
                arity,
            });
            pc = next;
        }
        if body.get(pc) != Some(&0xe9) || pc + 5 != body.len() {
            return Err(DISPATCH);
        }
        branch(body, pc + 1, trap - INVALID.len())?;
        Ok(Self {
            code: body,
            trap,
            entries,
            active: Vec::new(),
        })
    }

    fn function(&mut self, entry: Entry, budget: &mut usize) -> Result<Vec<Op>, Failure> {
        if self.active.contains(&entry.target) {
            return Err(TARGET);
        }
        self.active.push(entry.target);
        let ops = block(
            &self.code[..entry.end],
            entry.target + PROLOGUE.len(),
            entry.arity,
            self.trap,
            budget,
            Some(self),
        )?;
        self.active.pop();
        Ok(ops)
    }

    pub(super) fn expand(&mut self, target: usize, budget: &mut usize) -> Result<Op, Failure> {
        let entry = *self
            .entries
            .iter()
            .find(|e| e.target == target)
            .ok_or(TARGET)?;
        Ok(Op::Call(entry.arity, self.function(entry, budget)?))
    }
}

pub(in crate::translation) fn check(
    program: &syntax::Program,
    elf: &[u8],
    report: &mut Value,
    start: Instant,
    timeout: Duration,
) -> Result<(), Failure> {
    let timeout = timeout.min(Duration::from_secs(10));
    configure(report, timeout, "linux-x86-64-u64-calls-v1");
    report["protocol"] =
        "one decimal record per process: entry index and u64 arguments followed by LF and EOF"
            .into();
    report["translation_entries"] = json!([]);
    if program.functions.len() > 16
        || program
            .functions
            .iter()
            .any(|f| !f.requires.is_empty() || f.decreases.is_some())
    {
        return Err((
            "unsupported",
            "expected up to 16 acyclic scalar entries without requires",
        ));
    }
    let code = crate::translation::load(elf, 32).ok_or(DISPATCH)?;
    let mut image = Image::decode(program, code)?;
    let mut total = num_bigint::BigUint::default();
    for (index, f) in program.functions.iter().enumerate() {
        let entry = image.entries[index];
        let mut result = json!({"entry": index, "function": f.name,
            "expression": {"start": f.body.start, "end": f.body.end}});
        let mut budget = MAX_OPS;
        let checked = check_entry(
            program,
            f,
            || image.function(entry, &mut budget),
            &mut result,
            start,
            timeout,
        );
        if let Err(failure) = checked {
            report
                .as_object_mut()
                .unwrap()
                .extend(result.as_object().unwrap().clone());
            return Err(failure);
        }
        total += num_bigint::BigUint::from(1u8) << (64 * entry.arity);
        report["translation_entries"]
            .as_array_mut()
            .unwrap()
            .push(result);
    }
    report["inputs_checked"] = total.to_string().into();
    Ok(())
}
