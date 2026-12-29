use super::inputs::{Arguments, Position};
use super::*;
use crate::runtime::{IndexBound, IndexSite};

const ARRAY_BASE: u64 = 222;
pub(super) const READ_BYTE: u64 = 223;
pub(super) const STORE_BYTE: u64 = 224;
const DIAGNOSTIC: u64 = 225;
const SHOW_ARGUMENT: u64 = 226;
const MAP_BYTES: u64 = 227;
const UNMAP_BYTES: u64 = 228;
const COPY_BYTES: u64 = 229;
const ARGUMENT_COUNT: u64 = 230;
const MUL: u64 = 15;
const ADD: u64 = 13;
const SUB: u64 = 14;
const CHECK: u64 = 203;
const LT: u64 = 2;
const EQ: u64 = 4;
const LE: u64 = 6;

pub(super) fn has_bytes(block: &Block) -> bool {
    block.steps.iter().any(|(_, step)| match step {
        Step::Slice(..) | Step::Array(_, _, true) | Step::Storage(_) => true,
        Step::If(_, yes, no) => has_bytes(yes) || no.as_ref().is_some_and(has_bytes),
        Step::Lines(_, body) | Step::Loop(_, _, _, body) => has_bytes(body),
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

    pub(super) fn reserve_inputs(&mut self) -> Option<usize> {
        if !self
            .replay
            .scalars
            .values()
            .flatten()
            .any(|i| matches!(i, Position::Computed(..)))
        {
            return None;
        }
        self.input_sets.insert(String::new(), 0);
        let count = self.words.len() + 1;
        self.words
            .extend([CONSTANT, 0, ARGUMENT_COUNT, 0, MUL, 64, MAP_BYTES, 0]);
        self.store("", "inputs");
        self.load("", "inputs");
        self.words.extend([CHECK, 0]);
        Some(count)
    }

    fn input_base(&mut self, name: &str) {
        let next = self.input_sets.len() as u64;
        let offset = *self.input_sets.entry(name.into()).or_insert(next);
        self.load("", "inputs");
        self.words
            .extend([CONSTANT, offset, ARGUMENT_COUNT, 0, MUL, 64, ADD, 64]);
    }

    fn input_address(&mut self, name: &str) {
        self.input_base(name);
        self.load("", "position");
        self.words.extend([ADD, 64]);
    }

    fn each_input(&mut self, body: impl FnOnce(&mut Self)) {
        self.words.extend([CONSTANT, 1]);
        self.store("", "position");
        let scan = self.words.len() as u64;
        self.words.extend([LABEL, scan]);
        self.load("", "position");
        self.words.extend([ARGUMENT_COUNT, 0, COMPARE, LT]);
        let end = self.branch(IF_FALSE);
        body(self);
        self.load("", "position");
        self.words.extend([CONSTANT, 1, ADD, 64]);
        self.store("", "position");
        self.words.extend([JUMP, scan, LABEL, end]);
    }

    pub(super) fn scalar(&mut self, name: &str, value: &Expr, at: usize) -> Result<(), String> {
        let Some(positions) = self.replay.scalars.get(name).cloned() else {
            return self.expr(value, at);
        };
        self.reset_inputs("", &positions);
        self.recording = Some(String::new());
        self.expr(value, at)?;
        self.recording = None;
        if !self.input_sets.is_empty() {
            self.input_base("");
            self.input_base(name);
            self.words.extend([ARGUMENT_COUNT, 0, COPY_BYTES, 0]);
            return Ok(());
        }
        for i in positions {
            let field = i.field();
            self.load("", &field);
            self.store(name, &field);
        }
        Ok(())
    }

    fn reset_inputs(&mut self, name: &str, args: &Arguments) {
        if !self.input_sets.is_empty() {
            if !args.is_empty() {
                self.each_input(|p| {
                    p.input_address(name);
                    p.words.extend([CONSTANT, 0, STORE_BYTE, 0]);
                });
            }
            return;
        }
        for i in args {
            self.words.extend([CONSTANT, 0]);
            self.store(name, &i.field());
        }
    }

    pub(super) fn argument(&mut self, index: &Expr, span: &std::ops::Range<usize>) {
        if let Some(name) = self.recording.clone() {
            if !self.input_sets.is_empty() {
                self.store("", "position");
                self.load("", "position");
                self.words.extend([ARG, 0]);
                self.input_address(&name);
                self.words.extend([CONSTANT, 1, STORE_BYTE, 0]);
                return;
            }
            let position = match index {
                Expr::Number(i) => Position::Literal(*i),
                _ => Position::Computed(span.start, span.end),
            };
            let field = position.field();
            self.store(&name, &field);
            self.load(&name, &field);
        }
        self.words.extend([ARG, 0]);
    }

    fn copy_inputs(&mut self, name: &str, args: &Arguments) {
        if let Some(dest) = self.recording.clone() {
            if !self.input_sets.is_empty() && !args.is_empty() {
                self.each_input(|p| {
                    p.input_address(name);
                    p.words.extend([READ_BYTE, 0]);
                    let absent = p.branch(IF_FALSE);
                    p.input_address(&dest);
                    p.words.extend([CONSTANT, 1, STORE_BYTE, 0, LABEL, absent]);
                });
                return;
            }
            for i in args {
                let field = i.field();
                self.load(name, &field);
                let absent = self.branch(IF_FALSE);
                self.load(name, &field);
                self.store(&dest, &field);
                self.words.extend([LABEL, absent]);
            }
        }
    }

    pub(super) fn record_scalar(&mut self, name: &str) {
        if self.recording.is_some()
            && let Some(args) = self.replay.scalars.get(name).cloned()
        {
            self.copy_inputs(name, &args);
        }
    }

    fn failure(&mut self, slice: &Slice, conflict: Option<(&str, &str)>, args: &Arguments) {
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
        self.show_arguments(name, args, conflict.map(|(view, _)| view), all);
    }

    fn show_arguments(&mut self, name: &str, args: &Arguments, view: Option<&str>, all: Arguments) {
        if !self.input_sets.is_empty() && !all.is_empty() {
            self.each_input(|p| {
                if args.is_empty() {
                    p.words.extend([CONSTANT, 0]);
                } else {
                    p.input_address(name);
                    p.words.extend([READ_BYTE, 0]);
                }
                if let Some(view) = view
                    && !p.views[view].is_empty()
                {
                    p.input_address(view);
                    p.words.extend([READ_BYTE, 0, ADD, 64]);
                }
                let absent = p.branch(IF_FALSE);
                p.literal(TEXT, " arg(", None);
                p.load("", "position");
                p.words.extend([WRITE, 0]);
                p.literal(TEXT, ")=", None);
                p.load("", "position");
                p.words.extend([SHOW_ARGUMENT, 0, LABEL, absent]);
            });
        } else if all.iter().any(|i| matches!(i, Position::Computed(..))) {
            self.show_computed_arguments(name, args, view);
        } else {
            for i in all {
                let field = i.field();
                if args.contains(&i) {
                    self.load(name, &field);
                } else {
                    self.words.extend([CONSTANT, 0]);
                }
                if let Some(view) = view
                    && self.views[view].contains(&i)
                {
                    self.load(view, &field);
                    self.words.extend([ADD, 64]);
                }
                let absent = self.branch(IF_FALSE);
                let Position::Literal(i) = i else {
                    unreachable!()
                };
                self.literal(TEXT, &format!(" arg({i})="), None);
                self.words
                    .extend([CONSTANT, i, SHOW_ARGUMENT, 0, LABEL, absent]);
            }
        }
        self.literal(TEXT, "\n", None);
        self.words.extend([CONSTANT, 0, CHECK, 0]);
    }

    fn show_computed_arguments(&mut self, name: &str, args: &Arguments, view: Option<&str>) {
        self.words.extend([CONSTANT, 0]);
        self.store("", "last");
        let scan = self.words.len() as u64;
        self.words.extend([LABEL, scan, CONSTANT, u64::MAX]);
        self.store("", "next");
        let mut sources = vec![(name, args.clone())];
        if let Some(view) = view {
            sources.push((view, self.views[view].clone()));
        }
        for (source, positions) in sources {
            for position in positions {
                let field = position.field();
                self.load("", "last");
                self.load(source, &field);
                self.words.extend([COMPARE, LT]);
                let skip = self.branch(IF_FALSE);
                self.load(source, &field);
                self.load("", "next");
                self.words.extend([COMPARE, LT, IF_FALSE, skip]);
                self.load(source, &field);
                self.store("", "next");
                self.words.extend([LABEL, skip]);
            }
        }
        self.load("", "next");
        self.words.extend([CONSTANT, u64::MAX, COMPARE, LT]);
        let end = self.branch(IF_FALSE);
        self.literal(TEXT, " arg(", None);
        self.load("", "next");
        self.words.extend([WRITE, 0]);
        self.literal(TEXT, ")=", None);
        self.load("", "next");
        self.words.extend([SHOW_ARGUMENT, 0]);
        self.load("", "next");
        self.store("", "last");
        self.words.extend([JUMP, scan, LABEL, end]);
    }

    pub(super) fn slice(&mut self, slice: &Slice, body: &Block) -> Result<(), String> {
        let args = self.replay.slices[&slice.at].clone()?;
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
        let mut origins = vec![(slice.at, slice.owner.clone())];
        if let Some((_, other)) = &slice.choice {
            origins.push((other.at, other.owner.clone()));
        }
        self.origins.insert(slice.name.clone(), origins);
        self.views.insert(slice.name.clone(), args);
        self.block(body)?;
        self.origins.remove(&slice.name);
        self.views.remove(&slice.name);
        Ok(())
    }

    fn range(&mut self, slice: &Slice, args: &Arguments) -> Result<(), String> {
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
        let Expr::Offset(index, name, site) = &**index else {
            return Ok(false);
        };
        let key = format!("index@{}", site.span.start);
        let args = self.replay.index_arguments(index, &self.views);
        self.reset_inputs(&key, &args);
        let outer = self.recording.replace(key.clone());
        self.expr(index, at)?;
        self.recording = outer;
        self.copy_inputs(&key, &args);
        self.store(name, "index");
        self.load(name, "index");
        self.index_limit(name, site);
        self.check_index(name, site, &key, &args);
        if let Some(view) = self.views.get(name).cloned() {
            self.copy_inputs(name, &view);
        }
        if matches!(site.bound, IndexBound::Bytes(_)) {
            self.words.extend([ARRAY_BASE, self.arrays[name]]);
        } else {
            self.load(name, "base");
        }
        if matches!(site.bound, IndexBound::Slice) {
            self.load(name, "start");
            self.words.extend([ADD, 64]);
        }
        self.load(name, "index");
        self.words.extend([ADD, 64]);
        Ok(true)
    }

    pub(super) fn checked_byte(&mut self, at: usize) {
        self.store("", "byte");
        self.words.extend([CONSTANT, 255]);
        self.load("", "byte");
        self.words.extend([COMPARE, LT]);
        let valid = self.branch(IF_FALSE);
        self.words.extend([DIAGNOSTIC, 0]);
        self.literal(TEXT, "gilt: invalid byte ", None);
        self.load("", "byte");
        self.words.extend([WRITE, 0]);
        self.literal(TEXT, &format!(" at offset {at}\n"), None);
        self.words.extend([CONSTANT, 0, CHECK, 0, LABEL, valid]);
        self.load("", "byte");
    }

    fn index_limit(&mut self, name: &str, site: &IndexSite) {
        if let IndexBound::Bytes(len) = site.bound {
            self.words.extend([CONSTANT, len as u64]);
        } else {
            self.load(name, "len");
        }
    }

    fn check_index(&mut self, name: &str, site: &IndexSite, key: &str, args: &Arguments) {
        self.words.extend([COMPARE, LT, CONSTANT, 0, COMPARE, EQ]);
        let valid = self.branch(IF_FALSE);
        self.words.extend([DIAGNOSTIC, 0]);
        let span = &site.span;
        self.literal(
            TEXT,
            &format!(
                "gilt: index out of range at bytes {}..{}: `{name}`",
                span.start, span.end
            ),
            None,
        );
        let mut all = args.clone();
        let view = matches!(site.bound, IndexBound::Slice).then_some(name);
        if let Some(view) = view {
            all.extend(&self.views[view]);
            for (at, owner) in self.origins[view].clone() {
                self.load(view, "borrow");
                self.words.extend([CONSTANT, at as u64, COMPARE, EQ]);
                let other = self.branch(IF_FALSE);
                self.literal(
                    TEXT,
                    &format!(" (buffer `{owner}` borrowed at byte {at})"),
                    None,
                );
                self.words.extend([LABEL, other]);
            }
        }
        self.literal(TEXT, " index=", None);
        self.load(name, "index");
        self.words.extend([WRITE, 0]);
        self.literal(TEXT, " length=", None);
        self.index_limit(name, site);
        self.words.extend([WRITE, 0]);
        self.show_arguments(key, args, view, all);
        self.words.extend([LABEL, valid]);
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

    fn refusal(&mut self, at: usize, reason: u64) {
        self.words.extend([CONSTANT, reason]);
        self.store("", &format!("refusal{at}"));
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
                self.refusal(at, 1);
                self.load(name, "len");
                self.load(name, "cap");
                self.words.extend([COMPARE, LE]);
                let refused = self.branch(IF_FALSE);
                self.refusal(at, 2);
                self.load(name, "cap");
                self.load("", "remaining");
                self.words
                    .extend([COMPARE, LE, IF_FALSE, refused, CONSTANT, 0]);
                self.store(name, "base");
                self.load(name, "cap");
                let empty = self.branch(IF_FALSE);
                self.refusal(at, 3);
                self.load(name, "cap");
                self.words.extend([MAP_BYTES, 0]);
                self.store(name, "base");
                self.load(name, "base");
                self.words.extend([IF_FALSE, refused, LABEL, empty]);
                self.charge(name);
                self.owners.push(name.clone());
                self.block(yes)?;
                self.owners.pop();
                self.release(name);
                let end = self.branch(JUMP);
                self.words.extend([LABEL, refused]);
                self.block(no)?;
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
                    self.checked_byte(at);
                    self.store(name, "item");
                    self.words.extend([CONSTANT, 1]);
                }
                self.store(name, "extra");
                self.refusal(at, 1);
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
                self.refusal(at, 2);
                self.load(name, "need");
                self.load("", "remaining");
                self.words.extend([COMPARE, LE, IF_FALSE, refused]);
                self.refusal(at, 3);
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
                self.block(yes)?;
                let end = self.branch(JUMP);
                self.words.extend([LABEL, refused]);
                self.block(no)?;
                self.words.extend([LABEL, end]);
            }
        }
        Ok(())
    }
}
