use super::{Access, BTreeMap, BTreeSet, Diagnostic, OwnerAccess, Parsed, Parser, Step, c_string};

#[derive(Clone)]
struct SharedInput {
    param: String,
    name: String,
    roots: BTreeSet<String>,
    site: usize,
    exclusive: Option<(String, usize)>,
}

#[derive(Clone)]
enum Pattern<T> {
    Bind(T),
    Record(String, BTreeMap<String, Pattern<T>>),
    Variant(String, Box<Pattern<T>>),
}

#[derive(Clone)]
enum Kind {
    Scalar,
    Owned,
    Shared(SharedInput),
}

struct Payload {
    ty: String,
    shape: Pattern<usize>,
    kinds: Vec<Kind>,
}

impl Pattern<usize> {
    fn offset(&mut self, base: usize, depth: usize) -> bool {
        if depth > 64 {
            return false;
        }
        match self {
            Self::Bind(index) => {
                *index += base;
                true
            }
            Self::Record(_, fields) => fields
                .values_mut()
                .all(|field| field.offset(base, depth + 1)),
            Self::Variant(_, inner) => inner.offset(base, depth + 1),
        }
    }

    fn bindings(&self, pattern: Pattern<String>, params: &mut [String]) -> Result<(), String> {
        match (self, pattern) {
            (Self::Bind(index), Pattern::Bind(name)) => params[*index] = name,
            (Self::Record(name, fields), Pattern::Record(other, mut patterns))
                if *name == other =>
            {
                for (field, child) in fields {
                    let p = patterns
                        .remove(field)
                        .ok_or_else(|| format!("missing capture field `{field}`"))?;
                    child.bindings(p, params)?;
                }
                if let Some(extra) = patterns.keys().next() {
                    return Err(format!("unknown capture field `{extra}`"));
                }
            }
            (Self::Variant(name, inner), Pattern::Variant(other, p)) if *name == other => {
                inner.bindings(*p, params)?
            }
            (
                Self::Variant(value, _) | Self::Record(value, _),
                Pattern::Variant(pattern, _) | Pattern::Record(pattern, _),
            ) => {
                return Err(format!(
                    "task capture constructor `{pattern}` does not match `{value}`"
                ));
            }
            _ => return Err("task capture constructor does not match the value".to_owned()),
        }
        Ok(())
    }
}

#[derive(Default)]
struct Inputs {
    fields: Vec<(String, Kind)>,
    clear: String,
}

impl Inputs {
    fn emit(self) -> (String, Vec<Kind>, String) {
        let (values, kinds): (Vec<_>, Vec<_>) = self.fields.into_iter().unzip();
        let init = format!(
            ".inputs=(TaskInput[]){{{}}},.count={}",
            values.join(","),
            values.len()
        );
        (init, kinds, self.clear)
    }
}

fn transferred_buffer(source: &str) -> (String, String) {
    (
        format!(".data=v_{source},.len=len_{source},.cap=cap_{source},.budget=&remaining"),
        format!("v_{source}=NULL; len_{source}=cap_{source}=0;"),
    )
}

#[derive(Clone, Copy, PartialEq)]
enum TaskKind {
    Scalar,
    Send,
    Get,
}

#[derive(Clone, Copy)]
pub(super) struct Handle {
    slot: usize,
    kind: TaskKind,
    joined: bool,
}

#[derive(Default)]
pub(super) struct Tasks {
    pub(super) functions: String,
    pub(super) handles: BTreeMap<String, Handle>,
    pending: BTreeMap<usize, Vec<SharedInput>>,
    pub(super) records: BTreeMap<String, BTreeMap<String, String>>,
    variants: BTreeMap<String, (String, String)>,
    payloads: BTreeMap<String, Payload>,
    pub(super) live_payloads: BTreeSet<String>,
    building: Vec<SharedInput>,
    pub(super) channels: BTreeMap<String, usize>,
    depth: Option<usize>,
    base: usize,
    pub(super) timed: bool,
    pub(super) used: bool,
}

impl Tasks {
    fn register(&mut self, name: String, slot: usize, kind: TaskKind) {
        self.handles.insert(
            name,
            Handle {
                slot,
                kind,
                joined: false,
            },
        );
    }
}

impl Parser<'_> {
    pub(super) fn task_scope(&mut self) -> Parsed<(String, Step)> {
        if self.lines || self.document || self.walking {
            return Err(self.error("task scopes cannot run inside input readers"));
        }
        self.i += 1;
        let timed = self.tasks.timed;
        let deadline = if self.eat("(") {
            let deadline = self.deadline_name()?;
            self.expect(")")?;
            self.tasks.timed = true;
            format!("v_{deadline}")
        } else if timed {
            "task_scope->deadline".to_owned()
        } else if self.in_scope() {
            return Err(self.error("a nested task scope needs a deadline"));
        } else {
            "0".to_owned()
        };
        self.tasks.used = true;
        let depth = self.tasks.depth.replace(self.depth + 1);
        let base = self.tasks.base;
        self.tasks.base = self.tasks.handles.len();
        let required = u8::from(self.tasks.timed);
        let body = self.block()?;
        self.tasks.channels.retain(|_, d| *d <= self.depth);
        self.tasks.depth = depth;
        self.tasks
            .handles
            .retain(|_, handle| handle.slot < self.tasks.base);
        self.tasks.base = base;
        self.tasks.timed = timed;
        Ok((
            format!(
                "{{ TaskScope scope; begin_scope(&scope,{required},{deadline}); {} }}",
                body.code
            ),
            Step::Task,
        ))
    }

    fn suspend(&mut self, token: usize) -> Parsed<()> {
        let token = &self.tokens[token];
        for input in self.task_readers() {
            if let Some((owner, borrow)) = &input.exclusive {
                let roots = input.roots.iter().cloned().collect::<Vec<_>>().join(", ");
                return Err(Diagnostic::new(
                    "runtime",
                    format!(
                        "cannot suspend: task capture `{}` at byte {} retains exclusive slice `{owner}` borrowed at byte {borrow} from {roots}",
                        input.name, input.site
                    ),
                    token.start,
                    token.start + token.text.len(),
                ));
            }
        }
        for view in self.views.values_mut().filter(|v| !v.shared) {
            for origin in &mut view.origins {
                origin.owner_access.get_or_insert(OwnerAccess {
                    at: token.start,
                    action: Access::Suspend(token.start + token.text.len()),
                    branch: self.branch,
                });
            }
        }
        Ok(())
    }

    pub(super) fn check_drain(&mut self, base: usize, token: usize) -> Parsed<()> {
        if self.tasks.pending.range(base..).next().is_some() {
            self.suspend(token)?;
        }
        Ok(())
    }

    pub(super) fn finish_scope(&mut self, code: &mut String) -> Parsed<()> {
        if self.tasks.depth == Some(self.depth) {
            self.check_drain(self.tasks.base, self.i - 1)?;
            self.tasks.pending.split_off(&self.tasks.base);
            code.push_str("drain_tasks();\n");
        }
        Ok(())
    }

    pub(super) fn in_scope(&self) -> bool {
        self.tasks.depth.is_some()
    }

    fn task_name(&self) -> Parsed<String> {
        let name = self.peek();
        if !self.is_fresh_name() {
            return Err(self.error("expected a fresh task name"));
        }
        Ok(name.to_owned())
    }

    fn task_readers(&self) -> impl Iterator<Item = &SharedInput> {
        let stored = self
            .tasks
            .live_payloads
            .iter()
            .flat_map(|name| &self.tasks.payloads[name].kinds)
            .filter_map(|kind| match kind {
                Kind::Shared(input) => Some(input),
                _ => None,
            });
        self.tasks
            .pending
            .values()
            .flatten()
            .chain(stored)
            .chain(&self.tasks.building)
    }

    pub(super) fn check_task_write(&self, name: &str, at: usize) -> Parsed<()> {
        for input in self.task_readers() {
            for root in &input.roots {
                if root == name
                    || self
                        .views
                        .get(name)
                        .is_some_and(|v| v.roots().any(|r| r == root))
                {
                    return Err(Diagnostic::new(
                        "runtime",
                        format!(
                            "cannot modify `{name}`: owner `{root}` is shared by task capture `{}` at byte {}",
                            input.name, input.site
                        ),
                        at,
                        at + name.len(),
                    ));
                }
            }
        }
        Ok(())
    }

    fn shared_input(&mut self) -> Parsed<(String, SharedInput)> {
        let name = self.peek().to_owned();
        let site = self.tokens[self.i].start;
        if self.list_element(&name).is_some() {
            return Err(self.error("task sharing requires bytes"));
        }
        let mut roots = BTreeSet::from([name.clone()]);
        let mut exclusive = None;
        let input = if let Some(view) = self.views.get(&name) {
            if !view.shared {
                let mut message = format!("cannot share exclusive slice `{name}`");
                for origin in &view.origins {
                    message += &format!(
                        " borrowed from `{}` at byte {}",
                        origin.owner, origin.borrow
                    );
                    for root in &origin.roots {
                        if root != &origin.owner {
                            message += &format!(" (buffer `{root}`)");
                        }
                    }
                }
                return Err(self.error(&message));
            }
            roots = view.roots().cloned().collect();
            exclusive = self.slice_owners(&name).into_iter().find_map(|owner| {
                let parent = &self.views[owner];
                (!parent.shared).then(|| (owner.to_owned(), parent.origins[0].borrow))
            });
            format!(".data=v_{name}+start_{name},.len=count_{name},.cap=count_{name}")
        } else if self.bytes.contains(&name) {
            format!(".data=v_{name},.len=sizeof v_{name},.cap=sizeof v_{name}")
        } else {
            self.check_buffer(&name)?;
            format!(".data=v_{name},.len=len_{name},.cap=cap_{name}")
        };
        self.access(&name, site, Access::Read)?;
        self.i += 1;
        Ok((
            input,
            SharedInput {
                param: String::new(),
                name,
                roots,
                site,
                exclusive,
            },
        ))
    }

    fn slice_owners<'a>(&'a self, name: &'a str) -> BTreeSet<&'a str> {
        let mut owners = BTreeSet::new();
        let mut pending = vec![name];
        while let Some(view) = pending.pop() {
            for origin in &self.views[view].origins {
                if self.views.contains_key(&origin.owner) && owners.insert(origin.owner.as_str()) {
                    pending.push(&origin.owner);
                }
            }
        }
        owners
    }

    fn moved_input(&mut self) -> Parsed<String> {
        let source = self.peek().to_owned();
        let site = self.tokens[self.i].start;
        if self.views.contains_key(&source) {
            self.use_view(&source, site)?;
            let mut message = format!("cannot move slice `{source}`");
            let owners = self.slice_owners(&source);
            for (name, view) in &self.views {
                if name == &source
                    || owners.contains(name.as_str())
                    || (!view.shared && self.slice_owners(name).contains(source.as_str()))
                {
                    for origin in &view.origins {
                        message += &format!(
                            "; `{name}` borrows from `{}` at byte {}",
                            origin.owner, origin.borrow
                        );
                    }
                    continue;
                }
                if view.shared {
                    continue;
                }
                for origin in &self.views[&source].origins {
                    for other in view.origins.iter().filter(|o| o.owner == origin.owner) {
                        let overlap = match (origin.bounds, other.bounds) {
                            (Some((a, b)), Some((c, d))) if b <= c || d <= a => continue,
                            (Some(_), Some(_)) => "overlaps",
                            _ => "may overlap",
                        };
                        message += &format!(
                            "; `{source}` {overlap} slice `{name}` borrowed at byte {}",
                            other.borrow
                        );
                    }
                }
            }
            return Err(self.error(&format!("{message}; move the owner instead")));
        }
        self.check_buffer(&source)?;
        if self.lists.contains_key(&source) {
            return Err(self.error("task transfer requires a byte buffer"));
        }
        self.access(&source, site, Access::Move)?;
        self.moved.insert(source.clone(), site);
        self.i += 1;
        Ok(source)
    }

    fn task_pattern(&mut self, names: &mut BTreeSet<String>) -> Parsed<Pattern<String>> {
        self.enter()?;
        let name = self.task_name()?;
        if matches!(name.as_str(), "move" | "share") && self.tokens[self.i + 1].text == "(" {
            return Err(self.error("transfer operations cannot be variant patterns"));
        }
        self.i += 1;
        let pattern = if self.eat("{") {
            let mut fields = BTreeMap::new();
            loop {
                let field = self.peek().to_owned();
                if !field.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                    || fields.contains_key(&field)
                {
                    return Err(self.error("expected a fresh capture field"));
                }
                self.i += 1;
                self.expect(":")?;
                fields.insert(field, self.task_pattern(names)?);
                if !self.eat(",") || self.peek() == "}" {
                    break;
                }
            }
            self.expect("}")?;
            Pattern::Record(name, fields)
        } else if self.eat("(") {
            let payload = self.task_pattern(names)?;
            self.expect(")")?;
            Pattern::Variant(name, Box::new(payload))
        } else {
            if !names.insert(name.clone()) {
                self.i -= 1;
                return Err(self.error("duplicate task binding"));
            }
            Pattern::Bind(name)
        };
        self.depth -= 1;
        Ok(pattern)
    }

    pub(super) fn task_type(&self, name: &str) -> bool {
        matches!(name, "buffer" | "shared" | "u64" | "u8")
            || self.tasks.records.contains_key(name)
            || self.tasks.variants.values().any(|(ty, _)| ty == name)
    }

    pub(super) fn task_enum(&mut self) -> Parsed<(String, Step)> {
        if self.depth != 1 {
            return Err(self.error("declare task enums at program scope"));
        }
        self.i += 1;
        let ty = self.task_name()?;
        if self.task_type(&ty) {
            return Err(self.error("expected a fresh enum name"));
        }
        self.i += 1;
        self.expect("{")?;
        loop {
            let name = self.task_name()?;
            if self.tasks.variants.contains_key(&name) || matches!(name.as_str(), "move" | "share")
            {
                return Err(self.error("expected a fresh variant name"));
            }
            self.i += 1;
            self.expect("(")?;
            let inner = self.peek().to_owned();
            if !self.task_type(&inner) || inner == ty {
                return Err(self.error("unknown variant payload type"));
            }
            self.i += 1;
            self.expect(")")?;
            self.tasks.variants.insert(name, (ty.clone(), inner));
            if !self.eat(",") || self.peek() == "}" {
                break;
            }
        }
        self.expect("}")?;
        Ok((String::new(), Step::Task))
    }

    pub(super) fn is_payload(&self, name: &str) -> bool {
        self.tasks.payloads.contains_key(name)
    }

    pub(super) fn payload_constructor(&self) -> bool {
        if self.peek() != "=" {
            return false;
        }
        let name = self.tokens[self.i + 1].text;
        (self.tasks.records.contains_key(name) && self.tokens[self.i + 2].text == "{")
            || (self.tasks.variants.contains_key(name) && self.tokens[self.i + 2].text == "(")
            || (name == "move"
                && self.tokens[self.i + 2].text == "("
                && self.is_payload(self.tokens[self.i + 3].text))
    }

    pub(super) fn release_payloads(&self, code: &mut String) {
        for name in self.tasks.payloads.keys() {
            code.push_str(&format!("release_input(&payload_{name});"));
        }
    }

    pub(super) fn finish_payloads(&mut self, outer: &BTreeMap<String, usize>, code: &mut String) {
        self.tasks.payloads.retain(|name, _| {
            if outer.contains_key(name) {
                return true;
            }
            code.push_str(&format!("release_input(&payload_{name});"));
            self.moved.remove(name);
            self.tasks.live_payloads.remove(name);
            false
        });
    }

    pub(super) fn task_payload(&mut self, name: String) -> Parsed<(String, Step)> {
        if self.lines || self.document || self.walking {
            return Err(self.error("task values cannot be constructed inside input readers"));
        }
        self.tasks.used = true;
        self.expect("=")?;
        let mut inputs = Inputs::default();
        let (ty, shape) = self.task_input(None, None, &mut inputs)?;
        self.expect(";")?;
        self.tasks.building.clear();
        self.vars.insert(name.clone(), 0);
        self.tasks.live_payloads.insert(name.clone());
        let (input, kinds, clear) = inputs.emit();
        self.tasks
            .payloads
            .insert(name.clone(), Payload { ty, shape, kinds });
        Ok((
            format!("Task payload_{name}={{{input}}}; {clear}"),
            Step::Task,
        ))
    }

    fn task_record(
        &mut self,
        name: String,
        hint: Option<&Pattern<String>>,
        inputs: &mut Inputs,
    ) -> Parsed<(String, Pattern<usize>)> {
        let mut types = self.tasks.records.get(&name).cloned();
        let fields = match hint {
            Some(Pattern::Record(_, fields)) => Some(fields),
            _ => None,
        };
        if types.is_none()
            && (fields.is_none()
                || self.task_type(&name)
                || self.tasks.variants.contains_key(&name))
        {
            return Err(self.error("expected a declared record"));
        }
        self.i += 2;
        let mut values = BTreeMap::new();
        while self.peek() != "}" {
            let field = self.peek().to_owned();
            let field_ty = types.as_mut().and_then(|t| t.remove(&field));
            let pattern = fields.and_then(|f| f.get(&field));
            if values.contains_key(&field)
                || (types.is_some() && field_ty.is_none())
                || (fields.is_some() && pattern.is_none())
            {
                return Err(self.error("unknown or duplicate capture field"));
            }
            self.i += 1;
            self.expect(":")?;
            let (_, value) = self.task_input(field_ty.as_deref(), pattern, inputs)?;
            values.insert(field, value);
            if !self.eat(",") {
                break;
            }
        }
        if let Some(field) = types
            .as_ref()
            .and_then(|t| t.keys().next())
            .or_else(|| fields.and_then(|f| f.keys().find(|k| !values.contains_key(*k))))
        {
            return Err(self.error(&format!("missing capture field `{field}`")));
        }
        self.expect("}")?;
        Ok((name.clone(), Pattern::Record(name, values)))
    }

    fn task_input(
        &mut self,
        expected: Option<&str>,
        hint: Option<&Pattern<String>>,
        inputs: &mut Inputs,
    ) -> Parsed<(String, Pattern<usize>)> {
        self.enter()?;
        let start = self.i;
        let name = self.peek().to_owned();
        let next = self.tokens.get(self.i + 1).map(|t| t.text);
        let (ty, shape) = if next == Some("{") {
            self.task_record(name, hint, inputs)?
        } else if next == Some("(")
            && (self.tasks.variants.contains_key(&name)
                || matches!(hint, Some(Pattern::Variant(n, _)) if n == &name && !self.task_type(&name)))
        {
            let (ty, inner) = self
                .tasks
                .variants
                .get(&name)
                .cloned()
                .map_or_else(|| (String::new(), None), |(ty, inner)| (ty, Some(inner)));
            let pattern = match hint {
                Some(Pattern::Variant(_, p)) => Some(p.as_ref()),
                _ => None,
            };
            self.i += 2;
            let (_, child) = self.task_input(inner.as_deref(), pattern, inputs)?;
            self.expect(")")?;
            (ty, Pattern::Variant(name, Box::new(child)))
        } else if name == "move"
            && next == Some("(")
            && self.is_payload(self.tokens[self.i + 2].text)
        {
            self.i += 2;
            let source = self.peek().to_owned();
            if let Some(site) = self.moved.get(&source) {
                return Err(self.error(&format!("task value `{source}` moved at byte {site}")));
            }
            self.moved.insert(source.clone(), self.tokens[self.i].start);
            self.tasks.live_payloads.remove(&source);
            self.i += 1;
            self.expect(")")?;
            let payload = &self.tasks.payloads[&source];
            let mut shape = payload.shape.clone();
            if !shape.offset(inputs.fields.len(), self.depth) {
                return Err(self.error("nesting limit exceeded"));
            }
            for (index, kind) in payload.kinds.iter().enumerate() {
                if let Kind::Shared(input) = kind {
                    self.tasks.building.push(input.clone());
                }
                inputs
                    .fields
                    .push((format!("payload_{source}.inputs[{index}]"), kind.clone()));
            }
            inputs.clear += &format!("payload_{source}.count=0;");
            (payload.ty.clone(), shape)
        } else {
            let (ty, kind, value) =
                if matches!(name.as_str(), "move" | "share") && next == Some("(") {
                    self.i += 2;
                    let leaf = if name == "share" {
                        let (input, capture) = self.shared_input()?;
                        self.tasks.building.push(capture.clone());
                        ("shared", Kind::Shared(capture), input)
                    } else {
                        let source = self.moved_input()?;
                        let (value, clear) = transferred_buffer(&source);
                        inputs.clear += &clear;
                        ("buffer", Kind::Owned, value)
                    };
                    self.expect(")")?;
                    leaf
                } else {
                    let expr = self.expr(1)?;
                    if expected == Some("u8") {
                        ("u8", Kind::Scalar, format!(".scalar=checked({expr},256)"))
                    } else {
                        ("u64", Kind::Scalar, format!(".scalar={expr}"))
                    }
                };
            let index = inputs.fields.len();
            inputs.fields.push((format!("{{{value}}}"), kind));
            (ty.to_owned(), Pattern::Bind(index))
        };
        if let Some(expected) = expected
            && expected != ty
        {
            self.i = start;
            return Err(self.error(&format!("expected task input of type `{expected}`")));
        }
        self.depth -= 1;
        Ok((ty, shape))
    }

    fn new_task(&mut self) -> Parsed<(String, usize)> {
        if self.tasks.depth != Some(self.depth) {
            return Err(self.error(&format!(
                "{} must appear directly inside a task scope",
                self.peek()
            )));
        }
        let slot = self.tasks.handles.len();
        if slot == 64 {
            return Err(self.error("active scopes accept at most 64 children in total"));
        }
        self.i += 1;
        let handle = self.task_name()?;
        self.i += 1;
        self.expect("(")?;
        Ok((handle, slot))
    }

    pub(super) fn spawn_task(&mut self) -> Parsed<(String, Step)> {
        let id = self.i;
        let (handle, slot) = self.new_task()?;
        let mut names = BTreeSet::new();
        let start = self.tokens[self.i].start;
        let pattern = self.task_pattern(&mut names)?;
        let last = &self.tokens[self.i - 1];
        let end = last.start + last.text.len();
        self.expect("=")?;
        let mut inputs = Inputs::default();
        let (_, shape) = self.task_input(None, Some(&pattern), &mut inputs)?;
        let (mut input, kinds, clear) = inputs.emit();
        let mut params = vec![String::new(); kinds.len()];
        if let Err(message) = shape.bindings(pattern, &mut params) {
            return Err(Diagnostic::new("runtime", message, start, end));
        }
        let mut bind = String::new();
        let mut buffers = BTreeSet::new();
        self.tasks.building.clear();
        let pending = self.tasks.pending.entry(slot).or_default();
        for (index, (param, kind)) in params.into_iter().zip(kinds).enumerate() {
            let value = format!("task->inputs[{index}]");
            let qualifier = match kind {
                Kind::Scalar => {
                    bind += &format!("U v_{param}={value}.scalar;");
                    continue;
                }
                Kind::Owned => "",
                Kind::Shared(mut capture) => {
                    capture.param = param.clone();
                    pending.push(capture);
                    "const "
                }
            };
            bind += &format!(
                "{qualifier}uint8_t *v_{param}={value}.data; U len_{param}={value}.len, cap_{param}={value}.cap;"
            );
            buffers.insert(param);
        }
        self.expect(")")?;
        self.expect("{")?;
        let outer = std::mem::replace(&mut self.vars, names.into_iter().map(|n| (n, 0)).collect());
        let refusal = self.refusal.take();
        let outer_buffers = self.buffers.len();
        self.buffers.extend(buffers.iter().cloned());
        let mut body = String::new();
        let mut positions = 0;
        let mut statements = 0;
        while matches!(self.peek(), "print" | "write" | "assert" | "yield")
            || (buffers.contains(self.peek()) && self.tokens[self.i + 1].text == "[")
            || (self.peek() == "output" && self.tokens[self.i + 1].text == ".")
        {
            if let Some(input) = self.tasks.pending[&slot]
                .iter()
                .find(|i| i.param == self.peek())
                && self.tokens[self.i + 1].text == "["
            {
                let param = &input.param;
                let owners = input
                    .roots
                    .iter()
                    .map(|name| format!("`{name}`"))
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(self.error(&format!(
                    "cannot write `{param}`: shared capture `{}` at byte {} borrows from {owners}",
                    input.name, input.site
                )));
            }
            if self.peek() == "yield" && self.tokens[self.i + 1].text != "[" {
                self.i += 1;
                self.expect(";")?;
                body.push_str("yield_task();");
                statements = 0;
            } else {
                if statements > 0 {
                    body += &format!("if ({statements}%(GILT_TASK_BATCH)==0) yield_task();");
                }
                let at = self.i;
                let (code, step) = self.statement()?;
                if let Step::Assert(expr) = step {
                    let tokens = &self.tokens[at..self.i - 1];
                    let site = c_string(&tokens.iter().map(|t| t.text).collect::<String>());
                    positions = positions.max(tokens.iter().filter(|t| t.text == "arg").count());
                    body += &format!(
                        "{{ RangeInputs *range_recording=task->arguments;
                        if(range_recording) range_recording->count=0;
                        if(!({expr})) {{ task->assertion={site}; fail(\"assertion failed\"); }} }}"
                    );
                } else {
                    body.push_str(&code);
                }
                statements += 1;
            }
        }
        self.expect("return")?;
        let result = self.expr(1)?;
        self.expect(";")?;
        self.expect("}")?;
        self.vars = outer;
        self.refusal = refusal;
        self.buffers.truncate(outer_buffers);
        self.tasks.functions.push_str(&format!(
            "static U child_{id}(Task *task) {{ FILE *sink=stdout; {bind} {body} return {result}; }}\n"
        ));
        self.tasks.register(handle, slot, TaskKind::Scalar);
        if positions > 0 {
            input += &format!(
                ",.arguments=&(RangeInputs){{.positions=(U[{positions}]){{0}},.capacity={positions}}}"
            );
        }
        Ok((
            format!("spawn_task((Task){{.run=child_{id},{input},.state=PENDING}}); {clear}"),
            Step::Task,
        ))
    }

    fn channel_name(&mut self) -> Parsed<String> {
        let name = self.peek().to_owned();
        if self.tasks.channels.get(&name) != Some(&self.depth) {
            return Err(self.error("expected a channel directly in its declaring scope"));
        }
        self.i += 1;
        Ok(name)
    }

    pub(super) fn channel_statement(&mut self, op: &str) -> Parsed<(String, Step)> {
        if op == "channel" {
            if self.tasks.depth != Some(self.depth) {
                return Err(self.error("declare a channel directly inside a task scope"));
            }
            self.i += 1;
            let name = self.fresh_name()?;
            self.expect("[")?;
            let Ok(capacity @ 1..=64) = self.peek().parse::<u64>() else {
                return Err(self.error("expected a channel capacity of 1 through 64"));
            };
            self.i += 1;
            self.expect("]")?;
            self.expect(";")?;
            self.tasks.channels.insert(name.clone(), self.depth);
            return Ok((
                format!("Channel channel_{name}=new_channel({capacity});"),
                Step::Task,
            ));
        }
        let (handle, slot) = self.new_task()?;
        let channel = self.channel_name()?;
        self.expect(",")?;
        self.expect("move")?;
        self.expect("(")?;
        let source = self.moved_input()?;
        self.expect(")")?;
        self.expect(")")?;
        self.expect(";")?;
        self.tasks.register(handle, slot, TaskKind::Send);
        let (value, clear) = transferred_buffer(&source);
        Ok((
            format!("send_buffer(&channel_{channel},&(TaskInput){{{value}}}); {clear}"),
            Step::Task,
        ))
    }

    pub(super) fn scoped_get(&mut self) -> Parsed<(String, Step)> {
        if !self.services.imports.contains(&"std.v1.http") {
            return Err(self.error("declare `import std.v1.http;` at the start of the program"));
        }
        self.services
            .transfers
            .entry("http")
            .or_insert((self.tokens[self.i].start, "http"));
        self.i += 2;
        if self.peek() != "get" {
            return Err(self.error("expected `http.get`"));
        }
        let (handle, slot) = self.new_task()?;
        if self.peek().parse::<u64>() == Ok(0) {
            return Err(self.error("expected http argument index starting at 1"));
        }
        let index = self.number()?;
        self.expect(",")?;
        self.expect("move")?;
        self.expect("(")?;
        let source = self.moved_input()?;
        self.expect(")")?;
        self.expect(",")?;
        let body = self.expr(1)?;
        self.expect(",")?;
        let headers = self.expr(1)?;
        self.expect(",")?;
        let connect = self.expr(1)?;
        self.expect(",")?;
        let end = self.deadline_name()?;
        self.expect(")")?;
        self.expect(";")?;
        self.tasks.register(handle, slot, TaskKind::Get);
        let (value, clear) = transferred_buffer(&source);
        self.tasks.pending.entry(slot).or_default();
        Ok((
            format!(
                "start_get(&(TaskInput){{{value}}},{index}ULL,{body},{headers},{connect},v_{end}); {clear}"
            ),
            Step::Task,
        ))
    }

    pub(super) fn close_channel(&mut self) -> Parsed<(String, Step)> {
        self.i += 2;
        let channel = self.channel_name()?;
        self.expect(")")?;
        self.expect(";")?;
        Ok((format!("close_channel(&channel_{channel});"), Step::Task))
    }

    fn destination(&mut self) -> Parsed<String> {
        self.expect(",")?;
        let name = self.peek().to_owned();
        self.check_buffer(&name)?;
        if self.lists.contains_key(&name) {
            return Err(self.error("expected a byte buffer destination"));
        }
        self.access(&name, self.tokens[self.i].start, Access::Write)?;
        self.i += 1;
        Ok(format!("&v_{name},&len_{name},&cap_{name}"))
    }

    pub(super) fn task_result(&mut self, name: String) -> Parsed<(String, Step)> {
        let value = if self.peek() == "receive" {
            self.i += 2;
            let channel = self.channel_name()?;
            let dest = self.destination()?;
            format!("receive_buffer(&channel_{channel},{dest})")
        } else if self.peek() == "poll" {
            let Handle { slot, kind, .. } = self.task_handle("poll")?;
            if kind == TaskKind::Get {
                format!("poll_get({slot})")
            } else {
                format!("poll_send({slot})")
            }
        } else {
            let Handle { slot, kind, .. } = self.task_handle("join")?;
            if kind == TaskKind::Get {
                let dest = self.destination()?;
                format!("join_get({slot},{dest})")
            } else if kind == TaskKind::Send {
                let dest = self.destination()?;
                format!("join_send({slot},{dest})")
            } else {
                format!("join_task({slot})")
            }
        };
        self.expect(")")?;
        self.expect(";")?;
        self.vars.insert(name.clone(), 0);
        Ok((format!("U v_{name}={value};"), Step::Task))
    }

    fn task_handle(&mut self, operation: &str) -> Parsed<Handle> {
        let token = self.i;
        self.i += 2;
        let handle = self.peek().to_owned();
        if self.tasks.depth != Some(self.depth) {
            return Err(self.error(&format!(
                "{operation} must appear directly inside the handle's task scope"
            )));
        }
        let task = match self.tasks.handles.get_mut(&handle) {
            None => return Err(self.error("expected a task handle in this scope")),
            Some(task) if task.slot < self.tasks.base => {
                return Err(self.error("expected a task handle in this scope"));
            }
            Some(task) if task.joined => return Err(self.error("task handle already joined")),
            Some(task) => {
                task.joined = operation == "join";
                *task
            }
        };
        let slot = task.slot;
        if operation == "poll" && task.kind == TaskKind::Scalar {
            return Err(self.error("expected a send handle or HTTP request"));
        }
        self.i += 1;
        if self.tasks.pending.contains_key(&slot) && operation == "join" {
            self.suspend(token)?;
        }
        if task.kind != TaskKind::Get || operation == "join" {
            self.tasks.pending.remove(&slot);
        }
        Ok(task)
    }

    pub(super) fn cancel_task(&mut self) -> Parsed<(String, Step)> {
        let slot = self.task_handle("cancel")?.slot;
        self.expect(")")?;
        self.expect(";")?;
        Ok((
            format!("check_deadline(); cancel_task({slot});"),
            Step::Task,
        ))
    }
}
