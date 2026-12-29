use crate::syntax::{Expr, Kind, Program, Token, Type};

pub(super) struct Binding {
    pub sites: Vec<usize>,
    pub local_type: Option<Type>,
}

struct Lookup<'a> {
    name: &'a str,
    tokens: &'a [Token<'a>],
    function: Option<usize>,
    fields: std::collections::BTreeMap<usize, usize>,
    bindings: Vec<Binding>,
}

pub(super) fn resolve(program: &Program, tokens: &[Token], selected: Token) -> Option<Binding> {
    let name = selected.text;
    let declaration = program
        .functions
        .iter()
        .find(|f| f.name == name)
        .map(|f| f.name_start);
    lookup(program, tokens, name, declaration.map(|start| vec![start]))?
        .into_iter()
        .find(|b| b.sites.contains(&selected.start))
}

pub(super) fn calls(program: &Program, tokens: &[Token], name: &str) -> Option<Vec<usize>> {
    Some(
        lookup(program, tokens, name, Some(Vec::new()))?
            .into_iter()
            .next()?
            .sites,
    )
}

fn lookup(
    program: &Program,
    tokens: &[Token],
    name: &str,
    function: Option<Vec<usize>>,
) -> Option<Vec<Binding>> {
    let mut lookup = Lookup {
        name,
        tokens,
        bindings: Vec::new(),
        function: None,
        fields: Default::default(),
    };
    if let Some(sites) = function {
        lookup.bindings.push(Binding {
            sites,
            local_type: None,
        });
        lookup.function = Some(0);
    }
    for (id, record) in program.records.iter().enumerate() {
        if record.name == name {
            let index = lookup.declare(record.start, Some(Type::Record(id)));
            lookup.bindings[index].sites.extend(&record.uses);
        }
        if let Some(field) = record.fields.iter().find(|f| f.name == name) {
            let index = lookup.declare(field.start, Some(field.value));
            lookup.fields.insert(id, index);
        }
    }
    for f in &program.functions {
        let mut parameter = None;
        if let Some((_, ty)) = f.params.iter().find(|(param, _)| param == name) {
            let first = tokens.partition_point(|t| t.start <= f.name_start);
            let start = tokens[first..]
                .windows(2)
                .find(|pair| pair[0].text == name && pair[1].text == ":")?[0]
                .start;
            parameter = Some(lookup.declare(start, Some(*ty)));
        }
        for expr in f.requires.iter().chain([&f.body]) {
            lookup.visit(expr, parameter);
        }
        for expr in &f.ensures {
            lookup.visit(expr, if name == "result" { None } else { parameter });
        }
        if let Some(index) = parameter
            && f.decreases.as_deref() == Some(name)
        {
            let keyword = tokens.partition_point(|t| t.start < f.decreases_start);
            lookup.bindings[index].sites.push(tokens[keyword + 1].start);
        }
    }
    for test in &program.tests {
        lookup.visit(&test.body, None);
    }
    Some(lookup.bindings)
}

impl Lookup<'_> {
    fn declare(&mut self, start: usize, local_type: Option<Type>) -> usize {
        self.bindings.push(Binding {
            sites: vec![start],
            local_type,
        });
        self.bindings.len() - 1
    }

    fn field(&mut self, ty: Option<Type>, name: &str, start: usize) {
        if name == self.name
            && let Some(Type::Record(id)) = ty
            && let Some(&index) = self.fields.get(&id)
        {
            self.bindings[index].sites.push(start);
        }
    }

    fn visit(&mut self, expr: &Expr, local: Option<usize>) {
        let target = match &expr.kind {
            Kind::Name(name) if name == self.name => local,
            Kind::Call(name, _) if name == self.name => self.function,
            _ => None,
        };
        if let Some(index) = target {
            let first = self.tokens.partition_point(|t| t.start < expr.start);
            if let Some(token) = self.tokens[first..].iter().find(|t| t.text != "(") {
                self.bindings[index].sites.push(token.start);
            }
        }
        match &expr.kind {
            Kind::Field(input, field) => {
                self.field(input.ty, &field.name, field.start);
                self.visit(input, local);
            }
            Kind::Record(record) => {
                for field in &record.fields {
                    self.field(expr.ty, &field.name, field.start);
                    self.visit(&field.value, local);
                }
                if let Some(base) = &record.base {
                    self.visit(base, local);
                }
            }
            Kind::Call(_, args) => {
                for arg in args {
                    self.visit(arg, local);
                }
            }
            Kind::Binary(_, a, b) => {
                self.visit(a, local);
                self.visit(b, local);
            }
            Kind::If(cond, yes, no) | Kind::Slice(cond, yes, no) => {
                for child in [cond, yes, no] {
                    self.visit(child, local);
                }
            }
            Kind::Match(input, arms) => {
                self.visit(input, local);
                for arm in arms.iter() {
                    let scope = if arm.binding.as_deref() == Some(self.name) {
                        let body = self.tokens.partition_point(|t| t.start < arm.body.start);
                        let payload = arm.payload;
                        let binding = self.tokens[..body].iter().rfind(|t| t.text == self.name);
                        binding
                            .zip(payload)
                            .map(|(token, ty)| self.declare(token.start, Some(ty)))
                    } else {
                        local
                    };
                    self.visit(&arm.body, scope);
                }
            }
            Kind::Not(child)
            | Kind::Neg(child)
            | Kind::Convert(_, _, child)
            | Kind::Construct(_, Some(child)) => self.visit(child, local),
            Kind::Name(_)
            | Kind::Bool(_)
            | Kind::Number(_)
            | Kind::Decimal(..)
            | Kind::String(_)
            | Kind::Construct(_, None) => {}
        }
    }
}
