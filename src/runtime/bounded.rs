use super::{Block, Expr, Output, Step, parse};
use std::collections::BTreeMap;

pub const ITERATIONS: usize = 4;
pub const CELLS: usize = 8;
pub const LOCALS: usize = 8;
pub const OUTPUT: usize = 21;

pub struct Program {
    body: Block,
    pub cells: usize,
    pub store: usize,
    pub assertion: usize,
}

#[derive(Default)]
pub struct Outcome {
    pub stdout: String,
    pub exit: u8,
    pub at: usize,
    pub prints: Vec<usize>,
}

#[derive(Debug)]
pub enum Error {
    Invalid(super::Diagnostic),
    Unsupported,
    Limit(&'static str),
    Trap,
}

impl Program {
    pub fn new(source: &str) -> Result<Self, Error> {
        let body = parse(source).map_err(Error::Invalid)?;
        let mut cells = None;
        let mut store = None;
        let mut assertion = None;
        let mut locals = 0;
        let mut loops = 0;
        for (at, step) in &body.steps {
            match step {
                Step::Array(_, len, false) if cells.is_none() && *len > 0 => cells = Some(*len),
                Step::Init(..) => locals += 1,
                Step::Loop(_, _, _, block) => {
                    loops += 1;
                    for (at, step) in &block.steps {
                        match step {
                            Step::Assign(Expr::Index(..), _, false) if store.is_none() => {
                                store = Some(*at)
                            }
                            Step::Assign(Expr::Var(_), _, false)
                            | Step::Output(_, Output::Print) => (),
                            _ => return Err(Error::Unsupported),
                        }
                    }
                }
                Step::Assert(_) if assertion.is_none() => assertion = Some(*at),
                Step::Assign(Expr::Var(_), _, false) | Step::Output(_, Output::Print) => (),
                _ => return Err(Error::Unsupported),
            }
        }
        let cells = cells.ok_or(Error::Unsupported)?;
        if cells > CELLS || locals > LOCALS {
            return Err(Error::Limit("source memory bound exceeded"));
        }
        if loops != 1 {
            return Err(Error::Unsupported);
        }
        Ok(Self {
            body,
            cells,
            store: store.ok_or(Error::Unsupported)?,
            assertion: assertion.ok_or(Error::Unsupported)?,
        })
    }

    pub fn evaluate(&self, arg: u64) -> Result<Outcome, Error> {
        let mut state = State {
            arg,
            vars: BTreeMap::new(),
            array: vec![0; self.cells],
            result: Outcome::default(),
        };
        match state.run(&self.body) {
            Ok(()) => (),
            Err(Error::Trap) => state.result.exit = 2,
            Err(e) => return Err(e),
        }
        Ok(state.result)
    }
}

struct State<'a> {
    arg: u64,
    vars: BTreeMap<&'a str, u64>,
    array: Vec<u64>,
    result: Outcome,
}

impl<'a> State<'a> {
    fn value(&self, expr: &Expr) -> Result<u64, Error> {
        match expr {
            Expr::Number(n) => Ok(*n),
            Expr::Var(name) => self
                .vars
                .get(name.as_str())
                .copied()
                .ok_or(Error::Unsupported),
            Expr::Call(op, i, None) if op == "arg" && matches!(**i, Expr::Number(1)) => {
                Ok(self.arg)
            }
            Expr::Index(_, i, _) => self
                .array
                .get(usize::try_from(self.value(i)?).map_err(|_| Error::Trap)?)
                .copied()
                .ok_or(Error::Trap),
            Expr::Binary(op, a, b) if matches!(op.as_str(), "+" | "<" | "==") => {
                let (a, b) = (self.value(a)?, self.value(b)?);
                match op.as_str() {
                    "+" => a.checked_add(b).ok_or(Error::Trap),
                    "<" => Ok((a < b).into()),
                    "==" => Ok((a == b).into()),
                    _ => Err(Error::Unsupported),
                }
            }
            _ => Err(Error::Unsupported),
        }
    }

    fn run(&mut self, block: &'a Block) -> Result<(), Error> {
        for (at, step) in &block.steps {
            self.result.at = *at;
            match step {
                Step::Init(name, e) | Step::Assign(Expr::Var(name), e, false) => {
                    self.vars.insert(name, self.value(e)?);
                }
                Step::Array(..) => (),
                Step::Assign(Expr::Index(_, i, _), e, false) => {
                    let index = usize::try_from(self.value(i)?).map_err(|_| Error::Trap)?;
                    *self.array.get_mut(index).ok_or(Error::Trap)? = self.value(e)?;
                }
                Step::Loop(cond, _, _, body) => {
                    let mut count = 0;
                    while self.value(cond)? != 0 {
                        if count == ITERATIONS {
                            return Err(Error::Limit("source loop bound exceeded"));
                        }
                        count += 1;
                        self.run(body)?;
                        self.result.at = *at;
                    }
                }
                Step::Assert(e) => {
                    if self.value(e)? == 0 {
                        return Err(Error::Trap);
                    }
                }
                Step::Output(e, Output::Print) => {
                    self.result.prints.push(*at);
                    self.result
                        .stdout
                        .push_str(&format!("{}\n", self.value(e)?));
                    if self.result.stdout.len() > OUTPUT {
                        return Err(Error::Limit("source output bound exceeded"));
                    }
                }
                _ => return Err(Error::Unsupported),
            }
        }
        Ok(())
    }
}
