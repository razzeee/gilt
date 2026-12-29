use super::{BTreeMap, BigInt, Encoder, Expr, Program, Term, Type, Zero, and, range};
use crate::{
    engine::domain,
    syntax::{Arm, Case, RecordExpr},
};

pub(super) fn size(program: &Program, ty: Type) -> Result<BigInt, String> {
    domain::size(program, ty).ok_or_else(|| "symbolic type expansion exceeds 50000 nodes".into())
}

fn digit(value: &str, stride: &BigInt, radix: &BigInt, ty: Type) -> String {
    decode(format!("(mod (div {value} {stride}) {radix})"), ty)
}

fn decode(n: String, ty: Type) -> String {
    if ty == Type::Bool {
        format!("(= {n} 1)")
    } else if !ty.minimum().is_zero() {
        format!("(- {n} {})", -ty.minimum())
    } else {
        n
    }
}

fn integer(value: String, ty: Type) -> String {
    if ty == Type::Bool {
        format!("(ite {value} 1 0)")
    } else if !ty.minimum().is_zero() {
        format!("(+ {value} {})", -ty.minimum())
    } else {
        value
    }
}

impl Encoder<'_> {
    pub(super) fn bounds(&self, value: &str, ty: Type) -> Result<String, String> {
        if matches!(ty, Type::Record(_) | Type::Enum(_)) {
            let n = size(self.program, ty)?;
            Ok(format!("(and (<= 0 {value}) (< {value} {n}))"))
        } else {
            Ok(range(value, ty))
        }
    }

    pub(super) fn field(&self, id: usize, value: &str, name: &str) -> Result<String, String> {
        let mut stride = BigInt::from(1);
        for field in &self.program.records[id].fields {
            let radix = size(self.program, field.value)?;
            if field.name == name {
                return Ok(digit(value, &stride, &radix, field.value));
            }
            stride *= radix;
        }
        unreachable!()
    }

    pub(super) fn record(
        &mut self,
        record: &RecordExpr,
        env: &BTreeMap<String, String>,
        spec: bool,
    ) -> Result<Term, String> {
        let mut safe = Vec::new();
        let mut fields = BTreeMap::new();
        for field in &record.fields {
            let term = self.term(&field.value, env, spec)?;
            safe.push(term.safe);
            fields.insert(&field.name, term.value);
        }
        let base = if let Some(base) = &record.base {
            let term = self.term(base, env, spec)?;
            safe.push(term.safe);
            Some(term.value)
        } else {
            None
        };
        let mut stride = BigInt::from(1);
        let mut terms = vec!["0".to_string()];
        for field in &self.program.records[record.id].fields {
            let ty = field.value;
            let radix = size(self.program, ty)?;
            let value = if let Some(value) = fields.remove(&field.name) {
                safe.push(self.bounds(&value, ty)?);
                value
            } else {
                digit(base.as_ref().unwrap(), &stride, &radix, ty)
            };
            terms.push(format!("(* {stride} {})", integer(value, ty)));
            stride *= radix;
        }
        Ok(Term {
            value: format!("(+ {})", terms.join(" ")),
            safe: and(safe),
        })
    }

    pub(super) fn construct(
        &mut self,
        ty: Type,
        case: &Case,
        payload: Option<&Expr>,
        env: &BTreeMap<String, String>,
        spec: bool,
    ) -> Result<Term, String> {
        let mut offset = BigInt::zero();
        for earlier in ty.variants(&self.program.enums).take(case.tag()) {
            offset += self.case_width(earlier.payload(ty))?;
        }
        let mut term = Term {
            value: offset.to_string(),
            safe: "true".into(),
        };
        if let Some(e) = payload {
            let t = self.term(e, env, spec)?;
            let payload_ty = case.payload(ty).unwrap();
            term.safe = and([t.safe, self.bounds(&t.value, payload_ty)?]);
            term.value = format!("(+ {offset} {})", integer(t.value, payload_ty));
        }
        Ok(term)
    }

    fn case_width(&self, payload: Option<Type>) -> Result<BigInt, String> {
        payload.map_or_else(|| Ok(1.into()), |ty| size(self.program, ty))
    }

    pub(super) fn match_arms(
        &mut self,
        input: &Expr,
        arms: &[Arm],
        env: &BTreeMap<String, String>,
        spec: bool,
    ) -> Result<Term, String> {
        let v = self.term(input, env, spec)?;
        let mut end = size(self.program, input.ty.unwrap())?;
        let mut result: Option<Term> = None;
        for arm in arms.iter().rev() {
            let split = format!("(< {} {end})", v.value);
            end -= self.case_width(arm.payload)?;
            let mut local = env.clone();
            if let Some(name) = &arm.binding {
                let payload = format!("(- {} {end})", v.value);
                local.insert(name.clone(), decode(payload, arm.payload.unwrap()));
            }
            let next = self.term(&arm.body, &local, spec)?;
            result = Some(if let Some(other) = result {
                if arm.body.ty == Some(Type::String) {
                    let condition = Term {
                        value: split,
                        safe: "true".into(),
                    };
                    self.choice(condition, next, other)?
                } else {
                    Term {
                        value: format!("(ite {split} {} {})", next.value, other.value),
                        safe: format!("(ite {split} {} {})", next.safe, other.safe),
                    }
                }
            } else {
                next
            });
        }
        let mut term = result.ok_or("empty symbolic match")?;
        term.safe = and([v.safe, term.safe]);
        Ok(term)
    }
}
