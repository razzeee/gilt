use super::{BTreeMap, Parsed, Parser, Step, reserved_variable};

#[derive(Default)]
pub(super) struct Tasks {
    pub(super) functions: String,
    pub(super) handles: BTreeMap<String, (usize, bool)>,
    depth: Option<usize>,
    label: usize,
}

impl Tasks {
    pub(super) fn used(&self) -> bool {
        self.label != 0
    }
}

impl Parser<'_> {
    pub(super) fn task_scope(&mut self) -> Parsed<(String, Step)> {
        if self.tasks.depth.is_some() || self.lines || self.document || self.walking {
            return Err(self.error("task scopes cannot nest or run inside input readers"));
        }
        self.i += 1;
        self.tasks.label = self.i;
        self.tasks.depth = Some(self.depth + 1);
        let body = self.block()?;
        self.tasks.depth = None;
        self.tasks.handles.clear();
        Ok((body.code, Step::Task))
    }

    pub(super) fn finish_scope(&self, code: &mut String) {
        if self.tasks.depth == Some(self.depth) {
            code.push_str(&format!("drain_{}: drain_tasks();\n", self.tasks.label));
        }
    }

    pub(super) fn leave_scope(&mut self) -> Parsed<(String, Step)> {
        if self.tasks.depth.is_none() {
            return Err(self.error("leave requires a task scope"));
        }
        self.i += 2;
        Ok((format!("goto drain_{};", self.tasks.label), Step::Task))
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

    pub(super) fn spawn_task(&mut self) -> Parsed<(String, Step)> {
        if self.tasks.depth != Some(self.depth) {
            return Err(self.error("spawn must appear directly inside a task scope"));
        }
        let id = self.i;
        let slot = self.tasks.handles.len();
        if slot == 64 {
            return Err(self.error("a scope accepts at most 64 children"));
        }
        self.i += 1;
        let handle = self.task_name()?;
        self.i += 1;
        self.expect("(")?;
        let param = self.task_name()?;
        self.i += 1;
        self.expect("=")?;
        let input = self.expr(1)?;
        self.expect(")")?;
        self.expect("{")?;
        let outer = std::mem::take(&mut self.vars);
        self.vars.insert(param.clone(), 0);
        let mut body = String::new();
        while matches!(self.peek(), "print" | "write" | "assert")
            || (self.peek() == "output" && self.tokens[self.i + 1].text == ".")
        {
            body.push_str(&self.statement()?.0);
        }
        self.expect("return")?;
        let result = self.expr(1)?;
        self.expect(";")?;
        self.expect("}")?;
        self.vars = outer;
        self.tasks.functions.push_str(&format!(
            "static U child_{id}(U v_{param}) {{ FILE *sink=stdout; {body} return {result}; }}\n"
        ));
        self.tasks.handles.insert(handle, (slot, false));
        Ok((format!("spawn_task(child_{id},{input});"), Step::Task))
    }

    pub(super) fn join_task(&mut self, name: String) -> Parsed<(String, Step)> {
        self.i += 2;
        let handle = self.peek().to_owned();
        if self.tasks.depth != Some(self.depth) {
            return Err(self.error("join must appear directly inside the handle's task scope"));
        }
        let slot = match self.tasks.handles.get_mut(&handle) {
            None => return Err(self.error("expected a task handle in this scope")),
            Some((_, true)) => return Err(self.error("task handle already joined")),
            Some((slot, joined)) => {
                *joined = true;
                *slot
            }
        };
        self.i += 1;
        self.expect(")")?;
        self.expect(";")?;
        self.vars.insert(name.clone(), 0);
        Ok((format!("U v_{name}=join_task({slot});"), Step::Task))
    }
}
