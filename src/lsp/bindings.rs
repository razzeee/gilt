use crate::syntax::{Expr, Kind, Program, Token, Type};

pub(super) struct Binding {
    pub sites: Vec<usize>,
    pub local_type: Option<Type>,
}

struct Lookup<'a> {
    name: &'a str,
    tokens: &'a [Token<'a>],
    function: Option<usize>,
    bindings: Vec<Binding>,
}

pub(super) fn resolve(program: &Program, tokens: &[Token], selected: Token) -> Option<Binding> {
    let name = selected.text;
    let mut lookup = Lookup {
        name,
        tokens,
        bindings: Vec::new(),
        function: None,
    };
    if let Some(f) = program.functions.iter().find(|f| f.name == name) {
        lookup.function = Some(lookup.declare(f.name_start, None));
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
    lookup
        .bindings
        .into_iter()
        .find(|b| b.sites.contains(&selected.start))
}

impl Lookup<'_> {
    fn declare(&mut self, start: usize, local_type: Option<Type>) -> usize {
        self.bindings.push(Binding {
            sites: vec![start],
            local_type,
        });
        self.bindings.len() - 1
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
            Kind::Call(_, args) => {
                for arg in args {
                    self.visit(arg, local);
                }
            }
            Kind::Binary(_, a, b) => {
                self.visit(a, local);
                self.visit(b, local);
            }
            Kind::If(cond, yes, no) => {
                for child in [cond, yes, no] {
                    self.visit(child, local);
                }
            }
            Kind::Match(input, arms) => {
                self.visit(input, local);
                for arm in arms.iter() {
                    let scope = if arm.binding.as_deref() == Some(self.name) {
                        let body = self.tokens.partition_point(|t| t.start < arm.body.start);
                        let payload = input
                            .ty
                            .and_then(Type::cases)
                            .and_then(|cases| cases[arm.case.tag()].1);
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
            Kind::Not(child) | Kind::Construct(_, Some(child)) => self.visit(child, local),
            Kind::Name(_) | Kind::Bool(_) | Kind::Number(_) | Kind::Construct(_, None) => {}
        }
    }
}
