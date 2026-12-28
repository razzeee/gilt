use super::{Budget, Env, Signatures, Value, error, typed};
use crate::{
    Diagnostic,
    syntax::{Field, Program, Record, RecordExpr, Type},
};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn field_type<T>(record: &Record, field: &Field<T>) -> Result<Type, Diagnostic> {
    record
        .fields
        .iter()
        .find(|f| f.name == field.name)
        .map(|f| f.value)
        .ok_or_else(|| {
            field.error(format!(
                "unknown field `{}` on `{}`",
                field.name, record.name
            ))
        })
}

pub(super) fn infer_record(
    record: &mut RecordExpr,
    env: &BTreeMap<String, Type>,
    program: &Signatures,
    spec: bool,
    start: usize,
    end: usize,
) -> Result<Type, Diagnostic> {
    let layout = &program.records[record.id];
    let ty = Type::Record(record.id);
    let mut names = BTreeSet::new();
    for field in &mut record.fields {
        if !names.insert(field.name.as_str()) {
            return Err(field.error(format!(
                "duplicate field `{}` in `{}`",
                field.name, layout.name
            )));
        }
        let expected = field_type(layout, field)?;
        typed(&mut field.value, env, program, spec, expected).map_err(|mut d| {
            d.message = format!(
                "field `{}.{}` expects `{expected}`: {}",
                layout.name, field.name, d.message
            );
            d
        })?;
    }
    if let Some(base) = &mut record.base {
        typed(base, env, program, spec, ty)?;
    } else if let Some(field) = layout
        .fields
        .iter()
        .find(|f| !names.contains(f.name.as_str()))
    {
        return Err(Diagnostic::new(
            "record-field",
            format!("missing field `{}` in `{}`", field.name, layout.name),
            start,
            end,
        ));
    }
    Ok(ty)
}

impl Budget {
    pub(super) fn eval_record(
        &mut self,
        record: &RecordExpr,
        env: &Env,
        program: &Program,
        spec: bool,
    ) -> Result<Value, Diagnostic> {
        let mut fields = Env::new();
        for field in &record.fields {
            let value = self.eval(&field.value, env, program, spec)?;
            let ty = field_type(&program.records[record.id], field)?;
            if let Value::Number(n) = &value
                && ty
                    .maximum()
                    .is_some_and(|max| n < &ty.minimum() || *n > max)
            {
                return Err(error(
                    &field.value,
                    "argument-range",
                    format!("field `{}` outside {ty}", field.name),
                ));
            }
            fields.insert(field.name.clone(), value);
        }
        if let Some(base) = &record.base {
            let Value::Record(_, original) = self.eval(base, env, program, spec)? else {
                return Err(error(base, "type", "expected a record"));
            };
            for (name, value) in original {
                fields.entry(name).or_insert(value);
            }
        }
        Ok(Value::Record(record.name.clone(), fields))
    }
}
