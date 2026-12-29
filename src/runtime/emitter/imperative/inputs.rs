use super::*;

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Position {
    Literal(u64),
    Computed(usize, usize),
}

impl Position {
    pub(super) fn field(self) -> String {
        match self {
            Self::Literal(i) => format!("arg{i}"),
            Self::Computed(start, _) => format!("arg@{start}"),
        }
    }
}

pub(super) type Arguments = BTreeSet<Position>;

fn arguments<'a>(lookup: impl Fn(&str) -> Option<&'a Arguments> + Copy, expr: &Expr) -> Arguments {
    match expr {
        Expr::Var(name) => lookup(name).cloned().unwrap_or_default(),
        Expr::Arg(i, span) => match **i {
            Expr::Number(n) => Arguments::from([Position::Literal(n)]),
            _ => {
                let mut args = arguments(lookup, i);
                args.insert(Position::Computed(span.start, span.end));
                args
            }
        },
        Expr::Offset(i, name, _) => {
            let mut args = arguments(lookup, i);
            if let Some(view) = lookup(name) {
                args.extend(view);
            }
            args
        }
        Expr::Call(_, i, _) | Expr::Index(_, i, _) | Expr::BufferIndex(_, i) => {
            arguments(lookup, i)
        }
        Expr::Binary(_, a, b, _) => {
            let mut args = arguments(lookup, a);
            args.extend(arguments(lookup, b));
            args
        }
        _ => Arguments::new(),
    }
}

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
            self.values.entry(name).or_default().extend(args);
        }
    }

    fn slice(&self, source: &str, slice: &Slice) -> Result<Arguments, String> {
        let lookup = |name: &str| self.values.get(name);
        let mut args = arguments(lookup, &slice.start);
        args.extend(arguments(lookup, &slice.count));
        if let Some((condition, other)) = &slice.choice {
            args.extend(arguments(lookup, condition));
            args.extend(arguments(lookup, &other.start));
            args.extend(arguments(lookup, &other.count));
        }
        for &position in &args {
            if let Position::Computed(start, end) = position {
                return Err(format!(
                    "direct: unsupported computed argument in slice at bytes {start}..{end}: {}",
                    &source[start..end]
                ));
            }
        }
        Ok(args)
    }
}

#[derive(Default)]
pub(super) struct Replay {
    pub(super) scalars: BTreeMap<String, Arguments>,
    pub(super) slices: BTreeMap<usize, Result<Arguments, String>>,
}

impl Replay {
    pub(super) fn analyze(source: &str, block: &Block) -> Self {
        let mut replay = Self::default();
        if storage::has_bytes(block) {
            replay.block(source, block, Inputs::default());
        }
        replay
    }

    pub(super) fn index_arguments(
        &self,
        expr: &Expr,
        views: &BTreeMap<String, Arguments>,
    ) -> Arguments {
        arguments(
            |name| views.get(name).or_else(|| self.scalars.get(name)),
            expr,
        )
    }

    fn block(&mut self, source: &str, block: &Block, mut inputs: Inputs) -> Inputs {
        for (_, step) in &block.steps {
            let (yes, no) = match step {
                Step::Init(name, value) | Step::Assign(Expr::Var(name), value, false) => {
                    let args = arguments(|name| inputs.values.get(name), value);
                    if !args.is_empty() {
                        self.scalars.entry(name.clone()).or_default().extend(&args);
                    }
                    inputs.values.insert(name.clone(), args);
                    continue;
                }
                Step::Slice(slice, body) => {
                    let args = inputs.slice(source, slice);
                    if let Ok(args) = &args {
                        inputs.values.insert(slice.name.clone(), args.clone());
                    }
                    self.slices.insert(slice.at, args);
                    inputs = self.block(source, body, inputs);
                    inputs.values.remove(&slice.name);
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
