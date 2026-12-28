use super::{Diagnostic, EnumDecl, Parser, Program, Record, Token, Type};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

struct Template {
    start: usize,
    body: usize,
    params: Vec<String>,
}

struct Instance {
    name: String,
    template: String,
    arguments: Vec<Type>,
}

#[derive(Default)]
pub(super) struct Generics {
    pub(super) types_end: usize,
    pub(super) bindings: BTreeMap<String, Type>,
    templates: BTreeMap<String, Template>,
    pub(super) ranges: BTreeMap<usize, usize>,
    seen: BTreeMap<String, Vec<Type>>,
    pending: VecDeque<Instance>,
    current: Option<String>,
    expected_end: Option<usize>,
    pub(super) opaque: BTreeSet<usize>,
    originals: BTreeSet<String>,
}

impl Generics {
    pub(super) fn hide_instances(&self, program: &Program, hidden: &mut BTreeSet<String>) {
        hidden.extend(
            self.seen
                .keys()
                .filter(|name| !self.originals.contains(*name))
                .cloned(),
        );
        hidden.extend(
            self.opaque
                .iter()
                .map(|&id| program.records[id].name.clone()),
        );
    }
}

impl Program {
    pub fn require_non_generic_functions(&self, operation: &str) -> Result<(), Diagnostic> {
        if let Some(span) = self.generic_functions.first() {
            return Err(Diagnostic::new(
                "unsupported",
                format!("{operation} does not support generic functions; run `gilt samples`"),
                span.start,
                span.end,
            ));
        }
        Ok(())
    }
}

impl Parser<'_> {
    pub(super) fn collect_instantiations(&self, program: &mut Program) {
        program.type_arguments = self.generics.seen.clone();
        for &start in self.generics.ranges.keys() {
            if start >= self.generics.types_end {
                let name = self.tokens[start + 1];
                program.generic_functions.push(name.start..name.end());
            }
        }
    }

    pub(super) fn declare_template(&mut self, name: String) -> Result<(), Diagnostic> {
        let start = self.index - 2;
        self.expect("<")?;
        let mut params = vec![];
        loop {
            let token = *self.token();
            let param = self.name()?;
            if params.contains(&param) || matches!(param.as_str(), "Option" | "Result") {
                return Err(Diagnostic::new(
                    "name",
                    format!("invalid type parameter `{param}`"),
                    token.start,
                    token.end(),
                ));
            }
            params.push(param);
            if !self.at(",") {
                break;
            }
            self.take();
        }
        self.expect(">")?;
        self.generics.ranges.insert(start, self.index);
        self.generics.templates.insert(
            name,
            Template {
                start,
                body: self.index,
                params,
            },
        );
        Ok(())
    }

    pub(super) fn finish_template(&mut self) {
        *self.generics.ranges.last_entry().unwrap().get_mut() = self.index;
    }

    pub(super) fn declare_generic_functions(&mut self) -> Result<(), Diagnostic> {
        if self.generics.templates.is_empty()
            && !self.tokens[self.generics.types_end..]
                .windows(3)
                .any(|w| w[0].text == "fn" && w[2].text == "<")
        {
            return Ok(());
        }
        self.index = self.generics.types_end;
        let mut names = BTreeSet::new();
        while !self.at("") {
            if self.take().text != "fn" {
                continue;
            }
            let name = self.name()?;
            if (self.at("<")
                && (names.contains(&name)
                    || self.record_id(&name).is_some()
                    || self.enums.iter().any(|d| d.name == name)))
                || self.generics.templates.contains_key(&name)
            {
                return Err(self.error(format!("duplicate generic name `{name}`")));
            }
            names.insert(name.clone());
            if self.at("<") {
                self.declare_template(name)?;
                while !matches!(self.token().text, "" | "fn" | "test") {
                    self.take();
                }
                self.finish_template();
            }
        }
        self.index = 0;
        Ok(())
    }

    pub(super) fn next_declaration(&mut self) -> Result<bool, Diagnostic> {
        if self
            .generics
            .expected_end
            .is_some_and(|end| end != self.index)
        {
            return Err(self.error("unexpected tokens after generic declaration"));
        }
        if self.generics.current.is_none() {
            while let Some(&end) = self.generics.ranges.get(&self.index) {
                self.index = end;
            }
            if !self.at("") {
                return Ok(true);
            }
        }
        let Some(instance) = self.generics.pending.pop_front() else {
            return Ok(false);
        };
        let template = &self.generics.templates[&instance.template];
        self.index = template.start;
        self.generics.expected_end = Some(self.generics.ranges[&template.start]);
        self.generics.bindings = template
            .params
            .iter()
            .cloned()
            .zip(instance.arguments)
            .collect();
        self.generics.current = Some(instance.name);
        Ok(true)
    }

    pub(super) fn expand_templates(&mut self, program: &mut Program) -> Result<(), Diagnostic> {
        let mut opaque = BTreeMap::new();
        for start in self.generics.ranges.keys().copied().collect::<Vec<_>>() {
            let token = self.tokens[start + 1];
            let mut args = vec![];
            for param in &self.generics.templates[token.text].params {
                if self.record_id(param).is_some()
                    || self.enums.iter().any(|e| e.name == *param)
                    || self.generics.templates.contains_key(param)
                {
                    return Err(Diagnostic::new(
                        "name",
                        format!("type parameter `{param}` shadows a declaration"),
                        token.start,
                        token.end(),
                    ));
                }
                let ty = opaque.entry(param.clone()).or_insert_with(|| {
                    let id = self.records.len();
                    self.generics.opaque.insert(id);
                    self.records.push(Record {
                        name: param.clone(),
                        start: token.start,
                        uses: vec![],
                        fields: vec![],
                    });
                    Type::Record(id)
                });
                args.push(*ty);
            }
            let name = self.instantiate(token, args)?;
            self.generics.originals.insert(name);
        }
        self.declarations(program)
    }

    pub(super) fn declaration_name(&mut self) -> Result<String, Diagnostic> {
        let name = self.name()?;
        if let Some(current) = &self.generics.current {
            self.index = self.generics.templates[&name].body;
            return Ok(current.clone());
        }
        Ok(name)
    }

    pub(super) fn generic_type(&self) -> bool {
        self.generics
            .templates
            .get(self.token().text)
            .is_some_and(|t| t.start < self.generics.types_end)
    }

    pub(super) fn generic_expression(&self, token: Token<'_>) -> bool {
        self.generics.templates.contains_key(token.text)
            && matches!(self.token().text, "<" | "(" | "{")
    }

    pub(super) fn specialize(&mut self, token: Token<'_>) -> Result<String, Diagnostic> {
        let error = |message| Diagnostic::new("type", message, token.start, token.end());
        let arity = self.generics.templates[token.text].params.len();
        let missing = || {
            error(format!(
                "`{}` requires {arity} explicit type argument{}",
                token.text,
                if arity == 1 { "" } else { "s" }
            ))
        };
        if !self.at("<") {
            return Err(missing());
        }
        if self.depth >= 128 {
            return Err(error("type nesting exceeds 128".into()));
        }
        self.depth += 1;
        self.take();
        let mut arguments = vec![];
        for i in 0..arity {
            if i != 0 {
                if !self.at(",") {
                    return Err(missing());
                }
                self.take();
            }
            if self.at(">") || self.at("_") {
                return Err(missing());
            }
            arguments.push(self.ty()?);
        }
        if !self.at(">") {
            return Err(missing());
        }
        self.take();
        self.depth -= 1;
        self.instantiate(token, arguments)
    }

    fn instantiate(
        &mut self,
        token: Token<'_>,
        arguments: Vec<Type>,
    ) -> Result<String, Diagnostic> {
        let template = &self.generics.templates[token.text];
        let decl = self.tokens[template.start + 1];
        let mut name = format!("{}<", token.text);
        for (i, &ty) in arguments.iter().enumerate() {
            if i > 0 {
                name.push_str(", ");
            }
            match ty {
                Type::Record(id) => name.push_str(&self.records[id].name),
                _ => name.push_str(&ty.display_name(&self.enums)),
            }
            if name.len() > 4096 {
                return Err(Diagnostic::new(
                    "type",
                    "specialized name exceeds 4096 bytes",
                    token.start,
                    token.end(),
                ));
            }
        }
        name.push('>');
        if !self.generics.seen.contains_key(&name) {
            self.generics.seen.insert(name.clone(), arguments.clone());
            if self.generics.seen.len() > 256 {
                return Err(Diagnostic::new(
                    "type",
                    "generic expansion exceeds 256 instances",
                    token.start,
                    token.end(),
                ));
            }
            match self.tokens[template.start].text {
                "record" => self.records.push(Record {
                    name: name.clone(),
                    start: decl.start,
                    uses: vec![],
                    fields: vec![],
                }),
                "enum" => self.enums.push(EnumDecl {
                    name: name.clone(),
                    start: decl.start,
                    end: decl.end(),
                    builtin: false,
                    variants: vec![],
                }),
                _ => (),
            }
            self.generics.pending.push_back(Instance {
                name: name.clone(),
                template: token.text.into(),
                arguments,
            });
        }
        Ok(name)
    }
}
