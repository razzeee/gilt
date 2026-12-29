use super::*;

type Arguments = Result<BTreeSet<u64>, String>;

#[derive(Clone, Default, PartialEq)]
struct Inputs {
    values: BTreeMap<String, Arguments>,
    returned: bool,
}

impl Inputs {
    fn join(&mut self, other: Self) {
        if other.returned {
            return;
        }
        if self.returned {
            *self = other;
            return;
        }
        for (name, args) in other.values {
            let current = self
                .values
                .entry(name)
                .or_insert_with(|| Ok(BTreeSet::new()));
            if let Ok(positions) = current {
                match args {
                    Ok(more) => positions.extend(more),
                    Err(error) => *current = Err(error),
                }
            }
        }
    }

    fn arguments(&self, source: &str, expr: &Expr) -> Arguments {
        match expr {
            Expr::Var(name) => self
                .values
                .get(name)
                .cloned()
                .unwrap_or_else(|| Ok(BTreeSet::new())),
            Expr::Arg(i, span) => match **i {
                Expr::Number(n) => Ok(BTreeSet::from([n])),
                _ => Err(format!(
                    "direct: unsupported computed argument in slice at bytes {}..{}: {}",
                    span.start,
                    span.end,
                    &source[span.clone()]
                )),
            },
            Expr::Call(_, i, _)
            | Expr::Index(_, i, _)
            | Expr::BufferIndex(_, i)
            | Expr::Offset(i, ..) => self.arguments(source, i),
            Expr::Binary(_, a, b) => {
                let mut args = self.arguments(source, a)?;
                args.extend(self.arguments(source, b)?);
                Ok(args)
            }
            _ => Ok(BTreeSet::new()),
        }
    }

    fn slice(&self, source: &str, slice: &Slice) -> Arguments {
        let mut args = self.arguments(source, &slice.start)?;
        args.extend(self.arguments(source, &slice.count)?);
        if let Some((condition, other)) = &slice.choice {
            args.extend(self.arguments(source, condition)?);
            args.extend(self.arguments(source, &other.start)?);
            args.extend(self.arguments(source, &other.count)?);
        }
        Ok(args)
    }
}

#[derive(Default)]
pub(super) struct Replay {
    pub(super) scalars: BTreeMap<String, BTreeSet<u64>>,
    pub(super) slices: BTreeMap<usize, Arguments>,
}

impl Replay {
    pub(super) fn analyze(source: &str, block: &Block) -> Self {
        let mut replay = Self::default();
        if storage::has_bytes(block) {
            replay.block(source, block, Inputs::default());
        }
        replay
    }

    pub(super) fn index_arguments(&self, expr: &Expr, args: &mut BTreeSet<u64>) {
        match expr {
            Expr::Var(name) => {
                if let Some(positions) = self.scalars.get(name) {
                    args.extend(positions);
                }
            }
            Expr::Arg(index, _) => {
                if let Expr::Number(i) = **index {
                    args.insert(i);
                } else {
                    self.index_arguments(index, args);
                }
            }
            Expr::Call(_, i, _)
            | Expr::Index(_, i, _)
            | Expr::BufferIndex(_, i)
            | Expr::Offset(i, ..) => self.index_arguments(i, args),
            Expr::Binary(_, a, b) => {
                self.index_arguments(a, args);
                self.index_arguments(b, args);
            }
            _ => {}
        }
    }

    fn block(&mut self, source: &str, block: &Block, mut inputs: Inputs) -> Inputs {
        for (_, step) in &block.steps {
            let (yes, no) = match step {
                Step::Init(name, value) | Step::Assign(Expr::Var(name), value, false) => {
                    let args = inputs.arguments(source, value);
                    if let Ok(positions) = &args
                        && !positions.is_empty()
                    {
                        self.scalars
                            .entry(name.clone())
                            .or_default()
                            .extend(positions);
                    }
                    inputs.values.insert(name.clone(), args);
                    continue;
                }
                Step::Slice(slice, body) => {
                    self.slices.insert(slice.at, inputs.slice(source, slice));
                    inputs = self.block(source, body, inputs);
                    continue;
                }
                Step::Return => {
                    inputs.returned = true;
                    continue;
                }
                Step::Lines(_, body) | Step::Loop(_, _, _, body) => {
                    loop {
                        let before = inputs.clone();
                        let mut after = self.block(source, body, before.clone());
                        after
                            .values
                            .retain(|name, _| before.values.contains_key(name));
                        inputs.join(after);
                        if inputs == before {
                            break;
                        }
                    }
                    continue;
                }
                Step::If(_, yes, no) => (yes, no.as_ref()),
                Step::Storage(op) => match &**op {
                    Storage::Create(_, _, _, yes, no) | Storage::Grow(_, _, _, yes, no) => {
                        (yes, Some(no))
                    }
                    _ => continue,
                },
                _ => continue,
            };
            let taken = self.block(source, yes, inputs.clone());
            if let Some(no) = no {
                inputs = self.block(source, no, inputs);
            }
            inputs.join(taken);
        }
        inputs
    }
}
