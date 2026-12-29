use super::branches::{COMPARE, IF_FALSE, JUMP, LABEL, LOAD, comparison};
use crate::ir::{Arithmetic, Check, Comparison, Operand};
use crate::runtime::{Block, Expr, Output, Slice, Step, Storage, parse};
use std::collections::{BTreeMap, BTreeSet};

mod storage;

const CONSTANT: u64 = 12;
const RUNTIME: u64 = 200;
const RUNTIME_STDOUT: u64 = 221;
const STORE: u64 = 201;
const ARG: u64 = 202;
const WRITE: u64 = 204;
const PRINT: u64 = 205;
const WRAPPING_ADD: u64 = 206;
const ARRAY: u64 = 207;
const READ_ELEMENT: u64 = 208;
const WRITE_ELEMENT: u64 = 209;
const BYTES: u64 = 210;
const OPEN: u64 = 212;
const NEXT: u64 = 213;
const CLOSE: u64 = 214;
const LENGTH: u64 = 215;
const BYTE: u64 = 216;
const TEXT: u64 = 217;
const ARG_IS: u64 = 218;

pub fn direct_runtime(source: &str) -> Result<Vec<u8>, String> {
    let block = parse(source).map_err(|d| d.message)?;
    block
        .check_service_target("direct")
        .map_err(|d| format!("{} at byte {}", d.message, d.start))?;
    let entry = if block.output_call.is_some() {
        RUNTIME_STDOUT
    } else {
        RUNTIME
    };
    let mut program = Program {
        source,
        words: vec![entry, 0, 0],
        slots: BTreeMap::new(),
        arrays: BTreeMap::new(),
        inputs: BTreeMap::new(),
        views: BTreeMap::new(),
        recording: None,
        track_inputs: storage::has_slices(&block),
        owners: Vec::new(),
        returns: false,
    };
    program.block(&block)?;
    if program.returns {
        program.words.extend([LABEL, 0]);
    }
    program.words[1] = program.slots.len() as u64;
    program.words[2] = ((program.words.len() - 3) / 2) as u64;
    super::emit(program.words, None)
}

type Inputs = BTreeMap<String, Result<BTreeSet<u64>, String>>;

struct Program<'a> {
    source: &'a str,
    words: Vec<u64>,
    slots: BTreeMap<String, u64>,
    arrays: BTreeMap<String, u64>,
    inputs: Inputs,
    views: BTreeMap<String, BTreeSet<u64>>,
    recording: Option<String>,
    track_inputs: bool,
    owners: Vec<String>,
    returns: bool,
}

impl Program<'_> {
    fn unsupported(&self, kind: &str, at: usize) -> String {
        let operation = crate::runtime::operation_at(self.source, at);
        let end = at + operation.len();
        format!("direct: unsupported {kind} at bytes {at}..{end}: {operation}")
    }

    fn operand(&mut self, operand: Operand<&Expr>) -> Result<(), String> {
        self.expr(operand.value, operand.at)?;
        if let Some(check) = operand.check {
            self.words.extend(super::check(&check));
        }
        Ok(())
    }

    fn literal(&mut self, op: u64, text: &str, suffix: Option<u8>) {
        let len = text.len() + usize::from(suffix.is_some());
        self.words.extend([op, len as u64]);
        self.words.extend(text.bytes().chain(suffix).map(u64::from));
        if len % 2 == 1 {
            self.words.push(0);
        }
    }

    fn loop_body(&mut self, body: &Block) -> Result<(), String> {
        let before = self.inputs.clone();
        self.block(body)?;
        self.inputs = before;
        Ok(())
    }

    fn alternative(&mut self, before: Inputs, no: Option<&Block>) -> Result<(), String> {
        let yes = std::mem::replace(&mut self.inputs, before);
        if let Some(no) = no {
            self.block(no)?;
        }
        self.inputs.extend(yes);
        Ok(())
    }

    fn block(&mut self, block: &Block) -> Result<(), String> {
        let outer = self.owners.len();
        for (at, step) in &block.steps {
            match step {
                Step::Storage(operation) => self.storage(operation, *at)?,
                Step::Return => {
                    self.inputs.clear();
                    for name in self.owners.clone().iter().rev() {
                        self.release(name);
                    }
                    self.returns = true;
                    self.words.extend([JUMP, 0]);
                }
                Step::Lines(index, body) => {
                    self.words.extend([CONSTANT, *index, OPEN, 0]);
                    let start = self.words.len() as u64;
                    let end = start + 1;
                    self.words.extend([LABEL, start, NEXT, end]);
                    self.loop_body(body)?;
                    self.words.extend([JUMP, start, LABEL, end, CLOSE, 0]);
                }
                Step::Array(name, len, byte) => {
                    self.arrays
                        .insert(name.clone(), self.words.len() as u64 + 1);
                    self.words
                        .extend([if *byte { BYTES } else { ARRAY }, *len as u64]);
                }
                Step::Slice(slice, body) => self.slice(slice, body)?,
                Step::Assign(dst, value, _) if self.address(dst, *at)? => {
                    self.expr(value, *at)?;
                    self.checked_byte();
                    self.words.extend([storage::STORE_BYTE, 0]);
                }
                Step::Assign(Expr::Index(name, index, _), value, byte) => {
                    self.expr(index, *at)?;
                    self.expr(value, *at)?;
                    if *byte {
                        self.checked_byte();
                    }
                    self.words.extend([WRITE_ELEMENT, self.arrays[name]]);
                }
                Step::Init(name, value) | Step::Assign(Expr::Var(name), value, false) => {
                    if self.track_inputs && matches!(step, Step::Init(..)) {
                        let args = self.arguments(value);
                        if let Ok(positions) = &args {
                            self.reset_inputs(name, positions);
                            self.recording = Some(name.clone());
                        }
                        self.inputs.insert(name.clone(), args);
                    } else if let Some(Ok(args)) = self.inputs.remove(name) {
                        self.reset_inputs(name, &args);
                    }
                    self.expr(value, *at)?;
                    self.recording = None;
                    let next = self.slots.len() as u64;
                    let slot = *self.slots.entry(name.clone()).or_insert(next);
                    self.words.extend([STORE, slot]);
                }
                Step::Text(text, output) => {
                    self.literal(TEXT, text, matches!(output, Output::Print).then_some(b'\n'));
                }
                Step::Assert(value) => self.operand(Operand {
                    value,
                    at: *at,
                    check: Some(Check::Assertion),
                })?,
                Step::EmitByte(value) => self.operand(Operand {
                    value,
                    at: *at,
                    check: Some(Check::Byte),
                })?,
                Step::Output(value, Output::Write | Output::Print) => {
                    self.expr(value, *at)?;
                    let op = match step {
                        Step::Output(_, Output::Print) => PRINT,
                        _ => WRITE,
                    };
                    self.words.extend([op, 0]);
                }
                Step::Loop(cond, _, _, body) => {
                    let start = self.words.len() as u64;
                    let end = start + 1;
                    self.words.extend([LABEL, start]);
                    self.expr(cond, *at)?;
                    self.words.extend([IF_FALSE, end]);
                    self.loop_body(body)?;
                    self.words.extend([JUMP, start, LABEL, end]);
                }
                Step::If(cond, yes, no) => {
                    self.expr(cond, *at)?;
                    let otherwise = self.words.len() as u64;
                    let end = otherwise + 1;
                    self.words.extend([IF_FALSE, otherwise]);
                    let before = self.inputs.clone();
                    self.block(yes)?;
                    self.words.extend([JUMP, end, LABEL, otherwise]);
                    self.alternative(before, no.as_ref())?;
                    self.words.extend([LABEL, end]);
                }
                _ => return Err(self.unsupported("runtime statement", *at)),
            }
        }
        while self.owners.len() > outer {
            let name = self.owners.pop().unwrap();
            self.release(&name);
        }
        Ok(())
    }

    fn expr(&mut self, expr: &Expr, at: usize) -> Result<(), String> {
        let unsupported = || format!("direct: unsupported runtime expression at byte {at}");
        match expr {
            Expr::Length => self.words.extend([LENGTH, 0]),
            Expr::Call(op, index, Some(text)) if op == "arg_is" => {
                self.expr(index, at)?;
                self.literal(ARG_IS, text, Some(0));
            }
            Expr::Call(op, index, _) if op == "byte" => {
                self.expr(index, at)?;
                self.words.extend([BYTE, 0]);
            }
            Expr::Number(n) => self.words.extend([CONSTANT, *n]),
            Expr::Var(name) => {
                self.record_scalar(name);
                self.words.extend([LOAD, self.slots[name]]);
            }
            Expr::BufferSize(name, field) => self.load(name, field),
            _ if self.address(expr, at)? => self.words.extend([storage::READ_BYTE, 0]),
            Expr::Index(name, index, _) => {
                self.expr(index, at)?;
                self.words.extend([READ_ELEMENT, self.arrays[name]]);
            }
            Expr::Arg(index, _) => {
                self.expr(index, at)?;
                if let Expr::Number(i) = **index {
                    self.record_argument(i);
                }
                self.words.extend([ARG, 0]);
            }
            Expr::Binary(op, lhs, rhs) => {
                self.expr(lhs, at)?;
                if matches!(op.as_str(), "&&" | "||") {
                    let skip = self.words.len() as u64;
                    let end = skip + 1;
                    let or = u64::from(op == "||");
                    if or == 1 {
                        self.words.extend([CONSTANT, 0, COMPARE, 4]);
                    }
                    self.words.extend([IF_FALSE, skip]);
                    self.expr(rhs, at)?;
                    self.words.extend([
                        CONSTANT, 0, COMPARE, 5, JUMP, end, LABEL, skip, CONSTANT, or, LABEL, end,
                    ]);
                    return Ok(());
                }
                self.expr(rhs, at)?;
                self.words
                    .extend(if let Some(arithmetic) = Arithmetic::parse(op) {
                        [super::arithmetic(arithmetic), 64]
                    } else if let Some(cmp) = Comparison::parse(op) {
                        [COMPARE, comparison(cmp)]
                    } else if op == "wrapping_add" {
                        [WRAPPING_ADD, 0]
                    } else {
                        return Err(unsupported());
                    });
            }
            _ => return Err(unsupported()),
        }
        Ok(())
    }
}
