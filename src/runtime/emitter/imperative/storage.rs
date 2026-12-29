use super::*;

const ARRAY_BASE: u64 = 222;
pub(super) const READ_BYTE: u64 = 223;
pub(super) const STORE_BYTE: u64 = 224;
const DIAGNOSTIC: u64 = 225;
const SHOW_ARGUMENT: u64 = 226;
const MAP_BYTES: u64 = 227;
const UNMAP_BYTES: u64 = 228;
const COPY_BYTES: u64 = 229;
const ADD: u64 = 13;
const SUB: u64 = 14;
const CHECK: u64 = 203;
const LT: u64 = 2;
const EQ: u64 = 4;
const LE: u64 = 6;

pub(super) fn has_slices(block: &Block) -> bool {
    block.steps.iter().any(|(_, step)| match step {
        Step::Slice(..) => true,
        Step::If(_, yes, no) => has_slices(yes) || no.as_ref().is_some_and(has_slices),
        Step::Lines(_, body) | Step::Loop(_, _, _, body) => has_slices(body),
        Step::Storage(op) => match &**op {
            Storage::Create(_, _, _, yes, no) | Storage::Grow(_, _, _, yes, no) => {
                has_slices(yes) || has_slices(no)
            }
            _ => false,
        },
        _ => false,
    })
}

impl Program<'_> {
    fn store(&mut self, name: &str, field: &str) {
        let next = self.slots.len() as u64;
        let slot = *self.slots.entry(format!("{name}.{field}")).or_insert(next);
        self.words.extend([STORE, slot]);
    }

    pub(super) fn load(&mut self, name: &str, field: &str) {
        self.words
            .extend([LOAD, self.slots[&format!("{name}.{field}")]]);
    }

    fn branch(&mut self, op: u64) -> u64 {
        let label = self.words.len() as u64;
        self.words.extend([op, label]);
        label
    }

    pub(super) fn arguments(&self, expr: &Expr) -> Result<BTreeSet<u64>, String> {
        match expr {
            Expr::Var(name) => self
                .inputs
                .get(name)
                .cloned()
                .unwrap_or_else(|| Ok(BTreeSet::new())),
            Expr::Arg(i, span) => match **i {
                Expr::Number(n) => Ok(BTreeSet::from([n])),
                _ => Err(format!(
                    "direct: unsupported computed argument in slice at bytes {}..{}: {}",
                    span.start,
                    span.end,
                    &self.source[span.clone()]
                )),
            },
            Expr::Call(_, i, _)
            | Expr::Index(_, i, _)
            | Expr::BufferIndex(_, i)
            | Expr::Offset(i, _) => self.arguments(i),
            Expr::Binary(_, a, b) => {
                let mut args = self.arguments(a)?;
                args.extend(self.arguments(b)?);
                Ok(args)
            }
            _ => Ok(BTreeSet::new()),
        }
    }

    pub(super) fn reset_inputs(&mut self, name: &str, args: &BTreeSet<u64>) {
        for i in args {
            self.words.extend([CONSTANT, 0]);
            self.store(name, &format!("arg{i}"));
        }
    }

    pub(super) fn record_argument(&mut self, i: u64) {
        if let Some(name) = self.recording.clone() {
            self.words.extend([CONSTANT, 1]);
            self.store(&name, &format!("arg{i}"));
        }
    }

    pub(super) fn record_scalar(&mut self, name: &str) {
        if self.recording.is_some()
            && let Some(Ok(args)) = self.inputs.get(name).cloned()
        {
            for i in args {
                self.load(name, &format!("arg{i}"));
                let absent = self.branch(IF_FALSE);
                self.record_argument(i);
                self.words.extend([LABEL, absent]);
            }
        }
    }

    fn failure(&mut self, slice: &Slice, conflict: Option<(&str, &str)>, args: &BTreeSet<u64>) {
        let Slice {
            name,
            owner,
            at,
            branch,
            ..
        } = slice;
        self.words.extend([DIAGNOSTIC, 0]);
        let mut all = args.clone();
        if let Some((view, message)) = conflict {
            let (before, after) = message.split_once("%llu").unwrap();
            self.literal(TEXT, &format!("gilt: {before}"), None);
            self.load(view, "borrow");
            self.words.extend([WRITE, 0]);
            self.literal(
                TEXT,
                &format!("{} buffer_start=", after.replace("%s", owner)),
                None,
            );
            all.extend(&self.views[view]);
        } else {
            self.literal(TEXT, &format!("gilt: slice outside buffer at byte {at}: `{name}` of `{owner}` (buffer `{owner}`){branch} start="), None);
        }
        self.load(name, "start");
        self.words.extend([WRITE, 0]);
        self.literal(TEXT, " count=", None);
        self.load(name, "len");
        self.words.extend([WRITE, 0]);
        for i in all {
            let field = format!("arg{i}");
            if args.contains(&i) {
                self.load(name, &field);
            } else {
                self.words.extend([CONSTANT, 0]);
            }
            if let Some((view, _)) = conflict
                && self.views[view].contains(&i)
            {
                self.load(view, &field);
                self.words.extend([ADD, 64]);
            }
            let absent = self.branch(IF_FALSE);
            self.literal(TEXT, &format!(" arg({i})="), None);
            self.words
                .extend([CONSTANT, i, SHOW_ARGUMENT, 0, LABEL, absent]);
        }
        self.literal(TEXT, "\n", None);
        self.words.extend([CONSTANT, 0, CHECK, 0]);
    }

    pub(super) fn slice(&mut self, slice: &Slice, body: &Block) -> Result<(), String> {
        let mut args = self.arguments(&slice.start)?;
        args.extend(self.arguments(&slice.count)?);
        if let Some((condition, other)) = &slice.choice {
            args.extend(self.arguments(condition)?);
            args.extend(self.arguments(&other.start)?);
            args.extend(self.arguments(&other.count)?);
        }
        self.reset_inputs(&slice.name, &args);
        self.recording = Some(slice.name.clone());
        if let Some((condition, other)) = &slice.choice {
            self.expr(condition, slice.at)?;
            let otherwise = self.branch(IF_FALSE);
            self.range(slice, &args)?;
            let end = self.branch(JUMP);
            self.words.extend([LABEL, otherwise]);
            self.range(other, &args)?;
            self.words.extend([LABEL, end]);
        } else {
            self.range(slice, &args)?;
        }
        self.recording = None;
        self.views.insert(slice.name.clone(), args);
        self.block(body)?;
        self.views.remove(&slice.name);
        Ok(())
    }

    fn range(&mut self, slice: &Slice, args: &BTreeSet<u64>) -> Result<(), String> {
        let Slice {
            name, owner, at, ..
        } = slice;
        if self.views.contains_key(owner) {
            return Err(self.unsupported("nested slice", *at));
        }
        if self.owners.contains(owner) {
            self.load(owner, "base");
            self.load(owner, "len");
        } else {
            self.words.extend([
                ARRAY_BASE,
                self.arrays[owner],
                CONSTANT,
                slice.capacity as u64,
            ]);
        }
        self.store(name, "limit");
        self.store(name, "base");
        self.words.extend([CONSTANT, *at as u64]);
        self.store(name, "borrow");
        for (field, expr) in [("start", &slice.start), ("len", &slice.count)] {
            self.expr(expr, *at)?;
            self.store(name, field);
        }
        self.load(name, "len");
        let empty = self.branch(IF_FALSE);
        self.load(name, "start");
        self.load(name, "limit");
        self.words.extend([COMPARE, LT]);
        let outside = self.branch(IF_FALSE);
        self.load(name, "limit");
        self.load(name, "start");
        self.words.extend([SUB, 64]);
        self.load(name, "len");
        self.words.extend([COMPARE, LT]);
        let valid = self.branch(IF_FALSE);
        self.words.extend([LABEL, empty, LABEL, outside]);
        self.failure(slice, None, args);
        self.words.extend([LABEL, valid]);
        self.load(name, "start");
        self.load(name, "len");
        self.words.extend([ADD, 64]);
        self.store(name, "end");
        for (view, reader, message) in &slice.disjoint {
            if reader != view {
                return Err(self.unsupported("derived slice", *at));
            }
            self.load(name, "base");
            self.load(view, "base");
            self.words.extend([COMPARE, EQ]);
            let apart = self.branch(IF_FALSE);
            for (a, b) in [(name, view), (view, name)] {
                self.load(a, "start");
                self.load(b, "end");
                self.words.extend([COMPARE, LT, IF_FALSE, apart]);
            }
            self.failure(slice, Some((view, message)), args);
            self.words.extend([LABEL, apart]);
        }
        Ok(())
    }

    pub(super) fn address(&mut self, expr: &Expr, at: usize) -> Result<bool, String> {
        let (Expr::Index(_, index, _) | Expr::BufferIndex(_, index)) = expr else {
            return Ok(false);
        };
        let (index, name, slice) = match &**index {
            Expr::Offset(index, name) => (&**index, name, true),
            index => match expr {
                Expr::BufferIndex(name, _) => (index, name, false),
                _ => return Ok(false),
            },
        };
        self.expr(index, at)?;
        self.store(name, "index");
        self.load(name, "index");
        self.load(name, "len");
        self.check_index();
        self.load(name, "base");
        if slice {
            self.load(name, "start");
            self.words.extend([ADD, 64]);
        }
        self.load(name, "index");
        self.words.extend([ADD, 64]);
        Ok(true)
    }

    pub(super) fn checked_byte(&mut self) {
        self.store("", "byte");
        self.load("", "byte");
        self.words.extend([CONSTANT, 256]);
        self.check_index();
        self.load("", "byte");
    }

    fn check_index(&mut self) {
        self.words.extend([COMPARE, LT, CONSTANT, 0, COMPARE, EQ]);
        let valid = self.branch(IF_FALSE);
        self.words.extend([DIAGNOSTIC, 0]);
        self.literal(TEXT, "gilt: index out of range\n", None);
        self.words.extend([CONSTANT, 0, CHECK, 0, LABEL, valid]);
    }

    pub(super) fn release(&mut self, name: &str) {
        self.load(name, "cap");
        let empty = self.branch(IF_FALSE);
        self.load(name, "base");
        self.load(name, "cap");
        self.words.extend([UNMAP_BYTES, 0]);
        self.load("", "remaining");
        self.load(name, "cap");
        self.words.extend([ADD, 64]);
        self.store("", "remaining");
        self.words.extend([LABEL, empty]);
    }

    fn charge(&mut self, name: &str) {
        self.load("", "remaining");
        self.load(name, "cap");
        self.words.extend([SUB, 64]);
        self.store("", "remaining");
    }

    pub(super) fn storage(&mut self, op: &Storage, at: usize) -> Result<(), String> {
        match op {
            Storage::Budget(limit) => {
                self.expr(limit, at)?;
                self.store("", "remaining");
            }
            Storage::Create(name, len, cap, yes, no) => {
                self.expr(len, at)?;
                self.store(name, "len");
                self.expr(cap, at)?;
                self.store(name, "cap");
                self.load(name, "len");
                self.load(name, "cap");
                self.words.extend([COMPARE, LE]);
                let refused = self.branch(IF_FALSE);
                self.load(name, "cap");
                self.load("", "remaining");
                self.words
                    .extend([COMPARE, LE, IF_FALSE, refused, CONSTANT, 0]);
                self.store(name, "base");
                self.load(name, "cap");
                let empty = self.branch(IF_FALSE);
                self.load(name, "cap");
                self.words.extend([MAP_BYTES, 0]);
                self.store(name, "base");
                self.load(name, "base");
                self.words.extend([IF_FALSE, refused, LABEL, empty]);
                self.charge(name);
                self.owners.push(name.clone());
                let before = self.inputs.clone();
                self.block(yes)?;
                self.owners.pop();
                self.release(name);
                let end = self.branch(JUMP);
                self.words.extend([LABEL, refused]);
                self.alternative(before, Some(no))?;
                self.words.extend([LABEL, end]);
            }
            Storage::Move(name, source, fresh) => {
                if *fresh {
                    self.owners.push(name.clone());
                } else {
                    self.release(name);
                }
                for field in ["base", "len", "cap"] {
                    self.load(source, field);
                    self.store(name, field);
                    self.words.extend([CONSTANT, 0]);
                    self.store(source, field);
                }
            }
            Storage::Grow(name, value, append, yes, no) => {
                self.expr(value, at)?;
                if *append {
                    self.checked_byte();
                    self.store(name, "item");
                    self.words.extend([CONSTANT, 1]);
                }
                self.store(name, "extra");
                self.load(name, "extra");
                self.words.extend([CONSTANT, u64::MAX]);
                self.load(name, "len");
                self.words.extend([SUB, 64, COMPARE, LE]);
                let refused = self.branch(IF_FALSE);
                self.load(name, "len");
                self.load(name, "extra");
                self.words.extend([ADD, 64]);
                self.store(name, "need");
                self.load(name, "cap");
                self.load(name, "need");
                self.words.extend([COMPARE, LT]);
                let fits = self.branch(IF_FALSE);
                self.load(name, "need");
                self.load("", "remaining");
                self.words.extend([COMPARE, LE, IF_FALSE, refused]);
                self.load(name, "need");
                self.words.extend([MAP_BYTES, 0]);
                self.store(name, "next");
                self.load(name, "next");
                self.words.extend([IF_FALSE, refused]);
                self.load(name, "base");
                self.load(name, "next");
                self.load(name, "len");
                self.words.extend([COPY_BYTES, 0]);
                self.release(name);
                self.load(name, "next");
                self.store(name, "base");
                self.load(name, "need");
                self.store(name, "cap");
                self.charge(name);
                self.words.extend([LABEL, fits]);
                if *append {
                    self.load(name, "base");
                    self.load(name, "len");
                    self.words.extend([ADD, 64]);
                    self.load(name, "item");
                    self.words.extend([STORE_BYTE, 0]);
                    self.load(name, "need");
                    self.store(name, "len");
                }
                let before = self.inputs.clone();
                self.block(yes)?;
                let end = self.branch(JUMP);
                self.words.extend([LABEL, refused]);
                self.alternative(before, Some(no))?;
                self.words.extend([LABEL, end]);
            }
        }
        Ok(())
    }
}
