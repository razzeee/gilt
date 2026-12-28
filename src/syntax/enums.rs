use super::{Arm, Case, Diagnostic, Expr, Parser, Program, Type, fmt};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct EnumDecl {
    pub name: String,
    pub start: usize,
    pub end: usize,
    pub builtin: bool,
    pub variants: Vec<Arc<Variant>>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Variant {
    pub owner: usize,
    pub tag: usize,
    pub name: String,
    pub payload: Option<Type>,
}

impl Program {
    pub fn require_builtin_types(&self, operation: &str) -> Result<(), Diagnostic> {
        self.require_non_generic_functions(operation)?;
        if let Some(decl) = self.records.first() {
            return Err(Diagnostic::new(
                "unsupported",
                format!("{operation} does not support record `{}`", decl.name),
                decl.start,
                decl.start + decl.name.len(),
            ));
        }
        if let Some(decl) = self.enums.first() {
            let kind = if decl.builtin { "nested type" } else { "enum" };
            return Err(Diagnostic::new(
                "unsupported",
                format!("{operation} does not support {kind} `{}`", decl.name),
                decl.start,
                decl.end,
            ));
        }
        Ok(())
    }
}

impl Case {
    pub fn name(&self) -> &str {
        match self {
            Self::None => "None",
            Self::Some => "Some",
            Self::Ok => "Ok",
            Self::Err => "Err",
            Self::Variant(v) => &v.name,
        }
    }

    pub fn payload(&self, ty: Type) -> Option<Type> {
        match self {
            Self::Variant(v) => v.payload,
            _ => ty.cases()?[self.tag()].1,
        }
    }
}

impl Type {
    pub fn variants(self, enums: &[EnumDecl]) -> impl Iterator<Item = Case> + '_ {
        let declared = match self {
            Type::Enum(id) => enums[id].variants.as_slice(),
            _ => &[],
        };
        self.cases()
            .into_iter()
            .flatten()
            .map(|(case, _)| case)
            .chain(declared.iter().cloned().map(Case::Variant))
    }

    pub fn tagged(self) -> bool {
        matches!(self, Self::Enum(_) | Self::Option(_) | Self::Result(..))
    }

    pub(crate) fn check_arms(
        self,
        enums: &[EnumDecl],
        input: &Expr,
        arms: &mut [Arm],
    ) -> Result<(), Diagnostic> {
        let ty = self.display_name(enums);
        let cases: BTreeMap<_, _> = self
            .variants(enums)
            .map(|c| (c.name().to_owned(), c))
            .collect();
        if cases.is_empty() {
            return Err(Diagnostic::new(
                "type",
                "match requires an enum, Option or Result",
                input.start,
                input.end,
            ));
        }
        let mut seen = BTreeSet::new();
        for arm in arms.iter_mut() {
            let name = &arm.name;
            let error =
                |message| Diagnostic::new("type", message, arm.start, arm.start + name.len());
            let Some(case) = cases.get(name) else {
                return Err(error(format!("impossible arm `{name}` for {ty}")));
            };
            if !seen.insert(case.tag()) {
                return Err(error(format!("duplicate arm `{name}` for {ty}")));
            }
            arm.payload = case.payload(self);
            match (arm.payload, &arm.binding) {
                (Some(_), None) => {
                    return Err(error(format!("`{name}` requires a payload binding")));
                }
                (None, Some(_)) => return Err(error(format!("`{name}` takes no payload"))),
                _ => (),
            }
        }
        if let Some(case) = self.variants(enums).find(|c| !seen.contains(&c.tag())) {
            return Err(Diagnostic::new(
                "type",
                format!("non-exhaustive match for {ty}: missing `{case}`"),
                input.start,
                input.end,
            ));
        }
        arms.sort_by_key(|arm| cases[&arm.name].tag());
        Ok(())
    }

    pub fn display_name(self, enums: &[EnumDecl]) -> String {
        match self {
            Self::Enum(id) => enums[id].name.clone(),
            _ => self.to_string(),
        }
    }
}

impl fmt::Display for Case {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl serde::Serialize for Case {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

impl Parser<'_> {
    pub(super) fn declare_types(&mut self) -> Result<(), Diagnostic> {
        let mut names = BTreeSet::new();
        while self.at("record") || self.at("enum") {
            let record = self.take().text == "record";
            let start = self.token().start;
            let name = self.name()?;
            if matches!(name.as_str(), "Result" | "Option") || !names.insert(name.clone()) {
                return Err(Diagnostic::new(
                    "name",
                    format!("duplicate type `{name}`"),
                    start,
                    start + name.len(),
                ));
            }
            let generic = self.at("<");
            if generic {
                self.declare_template(name)?;
            } else if record {
                self.records.push(super::Record {
                    name,
                    start,
                    uses: vec![],
                    fields: vec![],
                });
            } else {
                self.enums.push(EnumDecl {
                    end: start + name.len(),
                    name,
                    start,
                    builtin: false,
                    variants: vec![],
                });
            }
            self.expect("{")?;
            while !self.at("}") && !self.at("") {
                self.take();
            }
            self.expect("}")?;
            if generic {
                self.finish_template();
            }
        }
        self.generics.types_end = self.index;
        self.index = 0;
        Ok(())
    }

    pub(super) fn nested_union(&mut self, start: usize, first: Type, second: Option<Type>) -> Type {
        let display = |ty: Type| match ty {
            Type::Record(id) => self.records[id].name.clone(),
            _ => ty.display_name(&self.enums),
        };
        let (name, cases) = match second {
            Some(e) => (
                format!("Result<{}, {}>", display(first), display(e)),
                [("Ok", Some(first)), ("Err", Some(e))],
            ),
            None => (
                format!("Option<{}>", display(first)),
                [("None", None), ("Some", Some(first))],
            ),
        };
        if let Some(id) = self.enums.iter().position(|d| d.name == name) {
            return Type::Enum(id);
        }
        let owner = self.enums.len();
        let variants = cases
            .into_iter()
            .enumerate()
            .map(|(tag, (name, payload))| {
                Arc::new(Variant {
                    owner,
                    tag,
                    name: name.into(),
                    payload,
                })
            })
            .collect();
        self.enums.push(EnumDecl {
            name,
            start,
            end: self.tokens[self.index - 1].end(),
            builtin: true,
            variants,
        });
        Type::Enum(owner)
    }

    pub(super) fn enum_decl(&mut self) -> Result<(), Diagnostic> {
        self.expect("enum")?;
        let name = self.declaration_name()?;
        let owner = self.enums.iter().position(|d| d.name == name).unwrap();
        self.expect("{")?;
        let mut variants = Vec::new();
        let mut seen = BTreeSet::new();
        while !self.at("}") {
            let start = self.token().start;
            let name = self.name()?;
            if !seen.insert(name.clone()) {
                return Err(Diagnostic::new(
                    "name",
                    format!("duplicate case `{name}`"),
                    start,
                    start + name.len(),
                ));
            }
            let payload = if self.at("(") {
                self.take();
                let ty = self.ty()?;
                self.expect(")")?;
                Some(ty)
            } else {
                None
            };
            variants.push(Arc::new(Variant {
                owner,
                tag: variants.len(),
                name,
                payload,
            }));
            if !self.at(",") {
                break;
            }
            self.take();
        }
        if variants.is_empty() {
            return Err(self.error(format!("enum `{name}` needs at least one case")));
        }
        self.expect("}")?;
        self.enums[owner].variants = variants;
        Ok(())
    }
}
