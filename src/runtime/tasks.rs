use super::{
    Access, BTreeMap, BTreeSet, Diagnostic, OwnerAccess, Parsed, Parser, Step, reserved_variable,
};

struct SharedInput {
    param: String,
    name: String,
    roots: BTreeSet<String>,
    site: usize,
}

enum Pattern {
    Bind(String),
    Record(String, BTreeMap<String, Pattern>),
    Variant(String, Box<Pattern>),
}

#[derive(Default)]
struct Inputs {
    values: Vec<String>,
    bind: String,
    clear: String,
    buffers: BTreeSet<String>,
}

#[derive(Default)]
pub(super) struct Tasks {
    pub(super) functions: String,
    pub(super) handles: BTreeMap<String, (usize, bool)>,
    pending: BTreeMap<usize, Vec<SharedInput>>,
    depth: Option<usize>,
    base: usize,
    pub(super) timed: bool,
    pub(super) used: bool,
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
        self.tasks.depth = depth;
        self.tasks
            .handles
            .retain(|_, (slot, _)| *slot < self.tasks.base);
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

    fn suspend(&mut self, token: usize) {
        let token = &self.tokens[token];
        for view in self.views.values_mut().filter(|v| !v.shared) {
            for origin in &mut view.origins {
                origin.owner_access.get_or_insert(OwnerAccess {
                    at: token.start,
                    action: Access::Suspend(token.start + token.text.len()),
                    branch: self.branch,
                });
            }
        }
    }

    pub(super) fn finish_scope(&mut self, code: &mut String) {
        if self.tasks.depth == Some(self.depth) {
            if !self.tasks.pending.split_off(&self.tasks.base).is_empty() {
                self.suspend(self.i - 1);
            }
            code.push_str("drain_tasks();\n");
        }
    }

    pub(super) fn in_scope(&self) -> bool {
        self.tasks.depth.is_some()
    }

    fn task_name(&self) -> Parsed<String> {
        let name = self.peek();
        if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            || reserved_variable(name)
            || self.vars.contains_key(name)
            || self.tasks.handles.contains_key(name)
        {
            return Err(self.error("expected a fresh task name"));
        }
        Ok(name.to_owned())
    }

    pub(super) fn check_task_write(&self, name: &str, at: usize) -> Parsed<()> {
        for input in self.tasks.pending.values().flatten() {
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

    fn shared_input(&mut self, param: String) -> Parsed<(String, SharedInput)> {
        let name = self.peek().to_owned();
        let site = self.tokens[self.i].start;
        if self.list_element(&name).is_some() {
            return Err(self.error("task sharing requires bytes"));
        }
        let mut roots = BTreeSet::from([name.clone()]);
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
                param,
                name,
                roots,
                site,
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

    fn task_pattern(&mut self, names: &mut BTreeSet<String>) -> Parsed<Pattern> {
        self.enter()?;
        let name = self.task_name()?;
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
                return Err(self.error("duplicate task binding"));
            }
            Pattern::Bind(name)
        };
        self.depth -= 1;
        Ok(pattern)
    }

    fn task_input(&mut self, pattern: Pattern, inputs: &mut Inputs, slot: usize) -> Parsed<()> {
        let param = match pattern {
            Pattern::Record(name, mut fields) => {
                self.expect(&name)?;
                self.expect("{")?;
                loop {
                    let field = fields
                        .remove(self.peek())
                        .ok_or_else(|| self.error("unknown or duplicate capture field"))?;
                    self.i += 1;
                    self.expect(":")?;
                    self.task_input(field, inputs, slot)?;
                    if !self.eat(",") || self.peek() == "}" {
                        break;
                    }
                }
                if let Some(field) = fields.keys().next() {
                    return Err(self.error(&format!("missing capture field `{field}`")));
                }
                return self.expect("}");
            }
            Pattern::Variant(name, payload) => {
                self.expect(&name)?;
                self.expect("(")?;
                self.task_input(*payload, inputs, slot)?;
                return self.expect(")");
            }
            Pattern::Bind(param) => param,
        };
        let index = inputs.values.len();
        let value = format!("task->inputs[{index}]");
        let input = if matches!(self.peek(), "move" | "share")
            && self.tokens[self.i + 1].text == "("
        {
            let share = self.peek() == "share";
            self.i += 2;
            let input = if share {
                let (input, capture) = self.shared_input(param.clone())?;
                self.tasks.pending.entry(slot).or_default().push(capture);
                input
            } else {
                let source = self.moved_input()?;
                inputs.clear += &format!("v_{source}=NULL; len_{source}=cap_{source}=0;");
                format!(".data=v_{source},.len=len_{source},.cap=cap_{source},.budget=&remaining")
            };
            self.expect(")")?;
            let qualifier = if share { "const " } else { "" };
            inputs.bind += &format!(
                "{qualifier}uint8_t *v_{param}={value}.data; U len_{param}={value}.len, cap_{param}={value}.cap;"
            );
            inputs.buffers.insert(param);
            input
        } else {
            inputs.bind += &format!("U v_{param}={value}.scalar;");
            format!(".scalar={}", self.expr(1)?)
        };
        inputs.values.push(format!("{{{input}}}"));
        Ok(())
    }

    pub(super) fn spawn_task(&mut self) -> Parsed<(String, Step)> {
        if self.tasks.depth != Some(self.depth) {
            return Err(self.error("spawn must appear directly inside a task scope"));
        }
        let id = self.i;
        let slot = self.tasks.handles.len();
        if slot == 64 {
            return Err(self.error("active scopes accept at most 64 children in total"));
        }
        self.i += 1;
        let handle = self.task_name()?;
        self.i += 1;
        self.expect("(")?;
        let mut names = BTreeSet::new();
        let pattern = self.task_pattern(&mut names)?;
        self.expect("=")?;
        let mut inputs = Inputs::default();
        self.tasks.pending.insert(slot, Vec::new());
        self.task_input(pattern, &mut inputs, slot)?;
        let Inputs {
            values,
            bind,
            clear,
            buffers,
        } = inputs;
        self.expect(")")?;
        self.expect("{")?;
        let outer = std::mem::replace(&mut self.vars, names.into_iter().map(|n| (n, 0)).collect());
        let outer_buffers = self.buffers.len();
        self.buffers.extend(buffers.iter().cloned());
        let mut body = String::new();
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
            } else {
                body.push_str(&self.statement()?.0);
            }
        }
        self.expect("return")?;
        let result = self.expr(1)?;
        self.expect(";")?;
        self.expect("}")?;
        self.vars = outer;
        self.buffers.truncate(outer_buffers);
        self.tasks.functions.push_str(&format!(
            "static U child_{id}(Task *task) {{ FILE *sink=stdout; {bind} {body} return {result}; }}\n"
        ));
        self.tasks.handles.insert(handle, (slot, false));
        let input = format!(
            ".inputs=(TaskInput[]){{{}}},.count={}",
            values.join(","),
            values.len()
        );
        Ok((
            format!("spawn_task((Task){{.run=child_{id},{input},.state=PENDING}}); {clear}"),
            Step::Task,
        ))
    }

    fn task_handle(&mut self, operation: &str) -> Parsed<usize> {
        let token = self.i;
        self.i += 2;
        let handle = self.peek().to_owned();
        if self.tasks.depth != Some(self.depth) {
            return Err(self.error(&format!(
                "{operation} must appear directly inside the handle's task scope"
            )));
        }
        let slot = match self.tasks.handles.get_mut(&handle) {
            None => return Err(self.error("expected a task handle in this scope")),
            Some((slot, _)) if *slot < self.tasks.base => {
                return Err(self.error("expected a task handle in this scope"));
            }
            Some((_, true)) => return Err(self.error("task handle already joined")),
            Some((slot, joined)) => {
                *joined = operation == "join";
                *slot
            }
        };
        self.i += 1;
        self.expect(")")?;
        self.expect(";")?;
        if self.tasks.pending.remove(&slot).is_some() && operation == "join" {
            self.suspend(token);
        }
        Ok(slot)
    }

    pub(super) fn cancel_task(&mut self) -> Parsed<(String, Step)> {
        let slot = self.task_handle("cancel")?;
        Ok((
            format!("check_deadline(); cancel_task({slot});"),
            Step::Task,
        ))
    }

    pub(super) fn join_task(&mut self, name: String) -> Parsed<(String, Step)> {
        let slot = self.task_handle("join")?;
        self.vars.insert(name.clone(), 0);
        Ok((format!("U v_{name}=join_task({slot});"), Step::Task))
    }
}
