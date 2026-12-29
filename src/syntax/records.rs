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
    pub(super) fn check_layouts(&self) -> Result<(), Diagnostic> {
        let mut heights = vec![None; self.records.len() + self.enums.len()];
        let mut path = Vec::new();
        for ty in (0..self.records.len())
            .map(Type::Record)
            .chain((0..self.enums.len()).map(Type::Enum))
        {
            self.layout_height(ty, &mut path, &mut heights)?;
        }
        Ok(())
    }

    fn layout_height(
        &self,
        ty: Type,
        path: &mut Vec<Type>,
        heights: &mut [Option<usize>],
    ) -> Result<usize, Diagnostic> {
        let (index, start, end) = match ty {
            Type::Record(i) => (
                i,
                self.records[i].start,
                self.records[i].start + self.records[i].name.len(),
            ),
            Type::Enum(i) => (
                self.records.len() + i,
                self.enums[i].start,
                self.enums[i].end,
            ),
            _ => return Ok(0),
        };
        let error = |message| Diagnostic::new("type", message, start, end);
        let declared = |t: &Type| !matches!(t, Type::Enum(i) if self.enums[*i].builtin);
        if declared(&ty)
            && let Some(first) = path.iter().position(|t| *t == ty)
        {
            let chain = path[first..]
                .iter()
                .copied()
                .chain([ty])
                .filter(declared)
                .map(|t| self.type_name(t))
                .collect::<Vec<_>>()
                .join(" -> ");
            return Err(error(format!("cyclic by-value layout: {chain}")));
        }
        if path.len() + heights[index].unwrap_or(1) > 128 {
            return Err(error("type nesting exceeds 128".into()));
        }
        if let Some(height) = heights[index] {
            return Ok(height);
        }
        path.push(ty);
        let mut height = 1;
        let visit = |child| -> Result<(), Diagnostic> {
            height = height.max(1 + self.layout_height(child, path, heights)?);
            Ok(())
        };
        match ty {
            Type::Record(i) => self.records[i]
                .fields
                .iter()
                .map(|f| f.value)
                .try_for_each(visit)?,
            Type::Enum(i) => self.enums[i]
                .variants
                .iter()
                .filter_map(|v| v.payload)
                .try_for_each(visit)?,
            _ => unreachable!(),
        }
        path.pop();
        heights[index] = Some(height);
        Ok(height)
    }

    pub fn type_name(&self, ty: Type) -> String {
        match ty {
            Type::Record(id) => self.records[id].name.clone(),
            _ => ty.display_name(&self.enums),
        }
    }
}

impl Parser<'_> {
    pub(super) fn record_id(&self, name: &str) -> Option<usize> {
        self.records
            .iter()
            .position(|r| r.name == name)
            .filter(|id| !self.generics.opaque.contains(id))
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
        let name = self.declaration_name()?;
        let id = self.record_id(&name).unwrap();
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
                value: self.ty()?,
            });
            if !self.at(",") {
                break;
            }
            self.take();
        }
        self.expect("}")?;
        self.records[id].fields = fields;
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
        self.format_fields(f, |expr| expr)
    }
}

impl RecordExpr {
    pub(super) fn format_fields<'a, T: fmt::Display>(
        &'a self,
        f: &mut fmt::Formatter<'_>,
        show: impl Fn(&'a Expr) -> T,
    ) -> fmt::Result {
        write!(f, "{} {{ ", super::generics::source_identifier(&self.name))?;
        for (i, field) in self.fields.iter().enumerate() {
            if i != 0 {
                f.write_str(", ")?;
            }
            write!(f, "{}: {}", field.name, show(&field.value))?;
        }
        if let Some(base) = &self.base {
            if !self.fields.is_empty() {
                f.write_str(", ")?;
            }
            write!(f, "..{}", show(base))?;
        }
        f.write_str(" }")
    }
}
