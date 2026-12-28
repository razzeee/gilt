use super::{Diagnostic, Expr, Parser, Program, Type, fmt};
use std::collections::BTreeSet;

#[derive(Clone, Debug)]
pub struct Field<T> {
    pub name: String,
    pub start: usize,
    pub value: T,
}

impl<T> Field<T> {
    pub fn error(&self, message: impl Into<String>) -> Diagnostic {
        Diagnostic::new(
            "record-field",
            message,
            self.start,
            self.start + self.name.len(),
        )
    }
}

#[derive(Clone, Debug)]
pub struct Record {
    pub name: String,
    pub start: usize,
    pub uses: Vec<usize>,
    pub fields: Vec<Field<Type>>,
}

#[derive(Clone, Debug)]
pub struct RecordExpr {
    pub id: usize,
    pub name: String,
    pub fields: Vec<Field<Expr>>,
    pub base: Option<Box<Expr>>,
}

impl Program {
    pub fn type_name(&self, ty: Type) -> String {
        match ty {
            Type::Record(id) => self.records[id].name.clone(),
            _ => ty.display_name(&self.enums),
        }
    }
}

impl Parser<'_> {
    pub(super) fn record_id(&self, name: &str) -> Option<usize> {
        self.records.iter().position(|r| r.name == name)
    }

    pub(super) fn field_name(&mut self) -> Result<Field<()>, Diagnostic> {
        Ok(Field {
            start: self.token().start,
            name: self.name()?,
            value: (),
        })
    }

    pub(super) fn record_declaration(&mut self) -> Result<(), Diagnostic> {
        self.expect("record")?;
        let start = self.token().start;
        let name = self.name()?;
        if self.record_id(&name).is_some()
            || self.enums.iter().any(|d| d.name == name)
            || matches!(name.as_str(), "Option" | "Result")
        {
            return Err(Diagnostic::new(
                "name",
                format!("duplicate type `{name}`"),
                start,
                start + name.len(),
            ));
        }
        self.expect("{")?;
        let mut fields = Vec::new();
        let mut names = BTreeSet::new();
        while !self.at("}") {
            let field = self.field_name()?;
            if !names.insert(field.name.clone()) {
                return Err(field.error(format!("duplicate field `{}` in `{name}`", field.name)));
            }
            self.expect(":")?;
            fields.push(Field {
                name: field.name,
                start: field.start,
                value: self.scalar()?.into(),
            });
            if !self.at(",") {
                break;
            }
            self.take();
        }
        self.expect("}")?;
        self.records.push(Record {
            name,
            start,
            uses: Vec::new(),
            fields,
        });
        Ok(())
    }

    pub(super) fn record_expr(&mut self, id: usize) -> Result<RecordExpr, Diagnostic> {
        self.expect("{")?;
        let mut fields = Vec::new();
        let mut base = None;
        while !self.at("}") {
            if self.at(".") {
                self.take();
                self.expect(".")?;
                base = Some(Box::new(self.expr(0)?));
                break;
            }
            let field = self.field_name()?;
            self.expect(":")?;
            fields.push(Field {
                name: field.name,
                start: field.start,
                value: self.expr(0)?,
            });
            if !self.at(",") {
                break;
            }
            self.take();
        }
        self.expect("}")?;
        Ok(RecordExpr {
            id,
            name: self.records[id].name.clone(),
            fields,
            base,
        })
    }
}

impl fmt::Display for RecordExpr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {{ ", self.name)?;
        for (i, field) in self.fields.iter().enumerate() {
            if i != 0 {
                f.write_str(", ")?;
            }
            write!(f, "{}: {}", field.name, field.value)?;
        }
        if let Some(base) = &self.base {
            if !self.fields.is_empty() {
                f.write_str(", ")?;
            }
            write!(f, "..{base}")?;
        }
        f.write_str(" }")
    }
}
