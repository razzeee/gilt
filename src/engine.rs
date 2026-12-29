use crate::{
    Diagnostic, Report,
    syntax::{Case, Expr, Function, Kind, Program, Type},
};
use num_bigint::BigInt;
use num_traits::{FromPrimitive, ToPrimitive, Zero};
use serde::{Serialize, Serializer};
use std::collections::{BTreeMap, BTreeSet};
pub(crate) mod domain;
mod records;

pub const MAX_CASES: usize = 65_536;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Number(BigInt),
    F32(u32),
    F64(u64),
    Bool(bool),
    String(String),
    Tagged(Case, Option<Box<Value>>),
    Record(String, Env),
}

impl Serialize for Value {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Bool(b) => serializer.serialize_bool(*b),
            Self::F32(bits) => serde_json::json!({"type":"f32","bits":format!("0x{bits:08x}")})
                .serialize(serializer),
            Self::F64(bits) => serde_json::json!({"type":"f64","bits":format!("0x{bits:016x}")})
                .serialize(serializer),
            Self::String(s) => serializer.serialize_str(s),
            Self::Record(name, fields) => {
                serde_json::json!({"record":name,"fields":fields}).serialize(serializer)
            }
            Self::Tagged(case, payload) => {
                serde_json::json!({"case":case,"payload":payload}).serialize(serializer)
            }
            Self::Number(n) => match n.to_u64() {
                Some(n) => serializer.serialize_u64(n),
                None if let Some(n) = n.to_i64() => serializer.serialize_i64(n),
                None => serializer.serialize_str(&n.to_string()),
            },
        }
    }
}

pub type Env = BTreeMap<String, Value>;

#[derive(Debug, Serialize)]
pub struct FunctionResult {
    pub name: String,
    pub status: &'static str,
    pub total_inputs: usize,
    pub admitted_inputs: usize,
}

fn error(expr: &Expr, code: &str, message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(code, message, expr.start, expr.end)
}

fn missing_precision(expr: &Expr) -> Diagnostic {
    error(
        expr,
        "type",
        "decimal literal needs a precision from context, such as `f32` or `f64`",
    )
}

fn merge(a: Type, b: Type) -> Option<Type> {
    if a == b {
        Some(a)
    } else if (a == Type::Decimal && b.is_float()) || (a == Type::Int && b.is_integer()) {
        Some(b)
    } else if (b == Type::Decimal && a.is_float()) || (b == Type::Int && a.is_integer()) {
        Some(a)
    } else {
        None
    }
}

struct Signature {
    index: usize,
    params: Vec<Type>,
    returns: Type,
}

struct Signatures<'a> {
    functions: BTreeMap<String, Signature>,
    records: &'a [crate::syntax::Record],
    enums: &'a [crate::syntax::EnumDecl],
    parameters: &'a BTreeSet<usize>,
}

impl Signatures<'_> {
    fn may_be_scalar_union(&self, ty: Type) -> bool {
        let parameter = |t| matches!(t, Type::Record(id) if self.parameters.contains(&id));
        parameter(ty)
            || matches!(ty, Type::Enum(id) if self.enums[id].builtin
            && self.enums[id].variants.iter().filter_map(|v| v.payload)
                .all(|t| parameter(t) || t.scalar().is_some()))
    }
}

fn string_measure(field: &crate::syntax::Field<()>) -> Result<fn(&str) -> usize, Diagnostic> {
    match field.name.as_str() {
        "scalar_count" => Ok(|s| s.chars().count()),
        "utf8_bytes" => Ok(str::len),
        _ => Err(Diagnostic::new(
            "type",
            "expected `scalar_count` or `utf8_bytes` on a string",
            field.start,
            field.start + field.name.len(),
        )),
    }
}

fn float_test(field: &crate::syntax::Field<()>, ty: Type) -> Result<fn(f64) -> bool, Diagnostic> {
    match field.name.as_str() {
        "is_finite" => Ok(f64::is_finite),
        "is_infinite" => Ok(f64::is_infinite),
        "is_nan" => Ok(f64::is_nan),
        _ => Err(Diagnostic::new(
            "type",
            format!(
                "unknown {ty} field `{}`; use `is_finite`, `is_infinite` or `is_nan`",
                field.name
            ),
            field.start,
            field.start + field.name.len(),
        )),
    }
}

fn float_binary<T: num_traits::Float>(
    expr: &Expr,
    op: &str,
    x: T,
    y: T,
    pack: impl FnOnce(T) -> Value,
) -> Result<Value, Diagnostic> {
    Ok(match op {
        "+" => pack(x + y),
        "-" => pack(x - y),
        "*" => pack(x * y),
        "/" => pack(x / y),
        "<" => Value::Bool(x < y),
        "<=" => Value::Bool(x <= y),
        ">" => Value::Bool(x > y),
        ">=" => Value::Bool(x >= y),
        _ => return Err(error(expr, "type", "invalid floating-point operator")),
    })
}

fn infer(
    expr: &mut Expr,
    env: &BTreeMap<String, Type>,
    program: &Signatures,
    spec: bool,
    expected: Option<Type>,
) -> Result<Type, Diagnostic> {
    let start = expr.start;
    let end = expr.end;
    let mismatch = || {
        Diagnostic::new(
            "type",
            "incompatible expression types (no implicit integer-width conversions)",
            start,
            end,
        )
    };
    let type_name = |ty: Type| {
        ty.name_with(program.records, program.enums, |name| {
            program.records.iter().any(|r| r.name == name)
                || program.enums.iter().any(|e| e.name == name)
        })
    };
    let width_error = |expected: Type, actual: Type, value: &Expr| {
        (expected != actual && expected.is_integer() && actual.is_integer()).then(|| {
            let min = expected.minimum();
            let max = expected.maximum().unwrap();
            let expected = type_name(expected);
            let actual = type_name(actual);
            error(
                value,
                "type",
                format!(
                    "expected `{expected}`, found `{actual}`; use `convert<{expected}>(value)` for values in {min}..={max}"
                ),
            )
        })
    };
    let combine = |lhs, rhs, value: &Expr| {
        merge(lhs, rhs).ok_or_else(|| {
            if [lhs, rhs]
                .iter()
                .any(|t| *t == Type::Decimal || t.is_float())
            {
                Diagnostic::new(
                    "type",
                    format!(
                        "incompatible expression types: `{}` and `{}`",
                        type_name(lhs),
                        type_name(rhs)
                    ),
                    start,
                    end,
                )
            } else {
                width_error(lhs, rhs, value).unwrap_or_else(mismatch)
            }
        })
    };
    if let Some(ty) = expected.filter(|t| t.tagged()) {
        match &mut expr.kind {
            Kind::Name(n)
                if !env.contains_key(n)
                    && let Some(case) = ty
                        .variants(program.enums)
                        .find(|c| c.name() == n && c.payload(ty).is_none()) =>
            {
                expr.kind = Kind::Construct(case, None);
            }
            Kind::Call(n, args)
                if args.len() == 1
                    && let Some(case) = ty
                        .variants(program.enums)
                        .find(|c| c.name() == n && c.payload(ty).is_some()) =>
            {
                expr.kind = Kind::Construct(case, args.pop().map(Box::new));
            }
            _ => (),
        }
    }
    let ty = match &mut expr.kind {
        Kind::Record(record) => records::infer_record(record, env, program, spec, start, end)?,
        Kind::Slice(input, offset, count) => {
            if infer(input, env, program, spec, Some(Type::String))? != Type::String {
                return Err(error(input, "type", "slice requires a string"));
            }
            for bound in [offset, count] {
                let ty = infer(bound, env, program, spec, Some(Type::U64))?;
                if merge(ty, Type::U64).is_none() {
                    return Err(error(bound, "type", "slice bounds must be u64"));
                }
            }
            Type::String
        }
        Kind::Field(input, field) => {
            let ty = match infer(input, env, program, spec, None)? {
                Type::Record(id) => records::field_type(&program.records[id], field)?,
                ty if ty.is_float() => {
                    float_test(field, ty)?;
                    Type::Bool
                }
                Type::Decimal => return Err(missing_precision(input)),
                Type::String => {
                    string_measure(field)?;
                    Type::U64
                }
                _ => {
                    return Err(error(
                        input,
                        "type",
                        "field selection requires a record, string, f32 or f64",
                    ));
                }
            };
            if spec && ty.is_integer() {
                Type::Int
            } else {
                ty
            }
        }
        Kind::Construct(case, payload) => {
            let ty = expected.ok_or_else(mismatch)?;
            let t = case.payload(ty);
            if ty.variants(program.enums).nth(case.tag()).as_ref() != Some(case)
                || payload.is_some() != t.is_some()
            {
                return Err(mismatch());
            }
            if let (Some(value), Some(t)) = (payload, t)
                && merge(infer(value, env, program, spec, Some(t))?, t).is_none()
            {
                return Err(error(
                    value,
                    "type",
                    format!("expected `{t}` payload for `{case}`"),
                ));
            }
            ty
        }
        Kind::Match(input, arms) => {
            let ty = infer(input, env, program, spec, None)?;
            ty.check_arms(program.enums, input, arms)?;
            let mut result = None;
            for arm in arms.iter_mut() {
                let mut local = env.clone();
                if let (Some(name), Some(t)) = (&arm.binding, arm.payload)
                    && (name == "_" || local.insert(name.clone(), t).is_some())
                {
                    return Err(error(
                        &arm.body,
                        "name",
                        "match payload requires a fresh name",
                    ));
                }
                let body = infer(&mut arm.body, &local, program, spec, expected)?;
                result = Some(match result {
                    Some(previous) => combine(previous, body, &arm.body)?,
                    None => body,
                });
            }
            result.ok_or_else(mismatch)?
        }
        Kind::Number(_) => Type::Int,
        Kind::Decimal(..) => Type::Decimal,
        Kind::Convert(destination, name, inner) => {
            let source = infer(inner, env, program, spec, None)?;
            if !(destination.is_integer() || destination.is_float())
                || !(source.is_integer()
                    || source.is_float()
                    || matches!(source, Type::Int | Type::Decimal))
            {
                let source = type_name(source);
                return Err(Diagnostic::new(
                    "type",
                    format!("cannot convert `{source}` to `{name}`: both types must be numeric"),
                    start,
                    end,
                ));
            }
            if spec && destination.is_integer() {
                Type::Int
            } else {
                *destination
            }
        }
        Kind::Neg(inner) => {
            let ty = infer(inner, env, program, spec, None)?;
            if !ty.is_signed() && !ty.is_float() && !matches!(ty, Type::Int | Type::Decimal) {
                return Err(error(
                    expr,
                    "type",
                    "unary minus requires a signed integer, f32 or f64",
                ));
            }
            ty
        }
        Kind::Bool(_) => Type::Bool,
        Kind::String(_) => Type::String,
        Kind::Name(name) => {
            let ty = env.get(name).copied().ok_or_else(|| {
                Diagnostic::new("name", format!("unknown variable `{name}`"), start, end)
            })?;
            if spec && ty.is_integer() {
                Type::Int
            } else {
                ty
            }
        }
        Kind::Not(inner) => {
            if infer(inner, env, program, spec, None)? != Type::Bool {
                return Err(mismatch());
            }
            Type::Bool
        }
        Kind::Binary(op, a, b) => {
            let lhs = infer(a, env, program, spec, None)?;
            let composite = matches!(lhs, Type::Record(_) | Type::Enum(_));
            let rhs = infer(b, env, program, spec, composite.then_some(lhs))?;
            let ty = combine(lhs, rhs, b)?;
            if !program.parameters.is_empty() && program.may_be_scalar_union(ty) {
                return Err(Diagnostic::new(
                    "type",
                    format!(
                        "`{op}` requires operands that cannot be scalar Option or Result values"
                    ),
                    start,
                    end,
                ));
            }
            if composite && !matches!(op.as_str(), "==" | "!=") {
                return Err(error(
                    expr,
                    "type",
                    "records and enums support only == and !=",
                ));
            }
            if ty.cases().is_some() {
                return Err(error(
                    expr,
                    "type",
                    "use match to inspect a scalar Option or Result",
                ));
            }
            match op.as_str() {
                "==" | "!=" => Type::Bool,
                "%" if ty == Type::Decimal || ty.is_float() => {
                    return Err(Diagnostic::new(
                        "unsupported",
                        format!("unsupported floating-point operator `{op}`"),
                        start,
                        end,
                    ));
                }
                "+" if ty == Type::String => Type::String,
                _ if ty == Type::String => {
                    return Err(error(expr, "type", "strings support only +, == and !="));
                }
                "&&" | "||" if ty == Type::Bool => Type::Bool,
                "<" | "<=" | ">" | ">=" if ty != Type::Bool => Type::Bool,
                "+" | "-" | "*" | "/" | "%" if ty != Type::Bool => ty,
                _ => return Err(mismatch()),
            }
        }
        Kind::If(c, a, b) => {
            if infer(c, env, program, spec, None)? != Type::Bool {
                return Err(mismatch());
            }
            let then_ty = infer(a, env, program, spec, expected)?;
            let else_ty = infer(b, env, program, spec, expected)?;
            combine(then_ty, else_ty, b)?
        }
        Kind::Call(name, args) => {
            let function = program.functions.get(name).ok_or_else(|| {
                Diagnostic::new("name", format!("unknown function `{name}`"), start, end)
            })?;
            if args.len() != function.params.len() {
                return Err(mismatch());
            }
            for (arg, expected) in args.iter_mut().zip(&function.params) {
                if merge(infer(arg, env, program, spec, Some(*expected))?, *expected).is_none() {
                    return Err(mismatch());
                }
            }
            if spec && function.returns.is_integer() {
                Type::Int
            } else {
                function.returns
            }
        }
    };
    if ty == Type::Decimal && expected.is_some_and(|t| !t.is_float()) {
        return Err(missing_precision(expr));
    }
    if let Some(d) = expected.and_then(|t| width_error(t, ty, expr)) {
        return Err(d);
    }
    if let Some(expected) = expected
        && merge(expected, ty).is_none()
        && [expected, ty]
            .iter()
            .any(|t| matches!(t, Type::Record(_) | Type::Enum(_)) || t.is_float())
    {
        let name = |t: Type| match t {
            Type::Record(id) => program.records[id].name.clone(),
            _ => t.display_name(program.enums),
        };
        return Err(error(
            expr,
            "type",
            format!("expected `{}`, found `{}`", name(expected), name(ty)),
        ));
    }
    expr.ty = Some(ty);
    Ok(ty)
}

fn resolve(
    expr: &mut Expr,
    expected: Type,
    program: &Signatures,
    spec: bool,
) -> Result<(), Diagnostic> {
    let inferred = expr.ty.unwrap();
    let ty = if inferred == Type::Decimal {
        if !expected.is_float() {
            return Err(missing_precision(expr));
        }
        expected
    } else if inferred == Type::Int && !spec {
        if expected == Type::Int {
            Type::U8
        } else {
            expected
        }
    } else {
        inferred
    };
    expr.ty = Some(ty);
    if !spec
        && !ty.is_signed()
        && !ty.is_float()
        && (matches!(expr.kind, Kind::Neg(_))
            || matches!(&expr.kind, Kind::Number(n) if n < &BigInt::ZERO))
    {
        return Err(error(
            expr,
            "type",
            "unary minus requires a signed integer context such as `i8`",
        ));
    }
    match &mut expr.kind {
        Kind::Field(input, _) => resolve(input, input.ty.unwrap(), program, spec)?,
        Kind::Slice(input, start, count) => {
            resolve(input, Type::String, program, spec)?;
            resolve(start, Type::U64, program, spec)?;
            resolve(count, Type::U64, program, spec)?;
        }
        Kind::Record(_) => (),
        Kind::Decimal(text, bits) => {
            let finite = if ty == Type::F32 {
                let value = text.parse::<f32>().unwrap();
                *bits = value.to_bits().into();
                value.is_finite()
            } else {
                f64::from_bits(*bits).is_finite()
            };
            if !finite {
                return Err(error(
                    expr,
                    "type",
                    format!("finite literal overflows `{ty}`"),
                ));
            }
        }
        Kind::Number(n) => {
            if !spec
                && let Some(max) = ty.maximum()
                && (*n < ty.minimum() || *n > max)
            {
                let min = ty.minimum();
                return Err(Diagnostic::new(
                    "type",
                    format!("integer literal does not fit {ty}: {n} is outside {min}..={max}"),
                    expr.start,
                    expr.end,
                ));
            }
        }
        Kind::Not(inner) => resolve(inner, Type::Bool, program, spec)?,
        Kind::Neg(inner) => resolve(inner, ty, program, spec)?,
        Kind::Convert(destination, _, inner) => {
            let context = if destination.is_float() && inner.ty == Some(Type::Int) {
                match &inner.kind {
                    Kind::Number(n) if n >= &BigInt::ZERO => Type::U64,
                    _ => Type::I64,
                }
            } else {
                *destination
            };
            resolve(inner, context, program, spec)?;
        }
        Kind::Construct(case, Some(value)) => {
            resolve(value, case.payload(ty).unwrap(), program, spec)?
        }
        Kind::Match(input, arms) => {
            resolve(input, input.ty.unwrap(), program, spec)?;
            for arm in arms.iter_mut() {
                resolve(&mut arm.body, ty, program, spec)?;
            }
        }
        Kind::Binary(op, a, b) => {
            let operand = if ["+", "-", "*", "/", "%"].contains(&op.as_str()) {
                ty
            } else {
                merge(a.ty.unwrap(), b.ty.unwrap()).unwrap()
            };
            resolve(a, operand, program, spec)?;
            resolve(b, operand, program, spec)?;
        }
        Kind::If(c, a, b) => {
            resolve(c, Type::Bool, program, spec)?;
            resolve(a, ty, program, spec)?;
            resolve(b, ty, program, spec)?;
        }
        Kind::Call(name, args) => {
            for (arg, expected) in args.iter_mut().zip(&program.functions[name].params) {
                resolve(arg, *expected, program, spec)?;
            }
        }
        _ => (),
    }
    Ok(())
}

fn typed(
    expr: &mut Expr,
    env: &BTreeMap<String, Type>,
    program: &Signatures,
    spec: bool,
    expected: Type,
) -> Result<(), Diagnostic> {
    if merge(infer(expr, env, program, spec, Some(expected))?, expected) != Some(expected) {
        return Err(error(
            expr,
            "type",
            "expression does not match its required type",
        ));
    }
    resolve(expr, expected, program, spec)
}

fn calls(expr: &Expr, result: &mut BTreeSet<String>) {
    visit_calls(expr, &mut |name, _| {
        result.insert(name.to_owned());
    });
}

pub(crate) fn visit_calls<'a>(expr: &'a Expr, visit: &mut impl FnMut(&'a str, &'a Expr)) {
    visit_expr(expr, &mut |node| {
        if let Kind::Call(name, _) = &node.kind {
            visit(name, node);
        }
    });
}

pub(crate) fn reject_float_conversions(
    program: &Program,
    operation: &str,
) -> Result<(), Diagnostic> {
    if program.first_conversion.is_none()
        || (program.first_f32.is_none() && program.first_f64.is_none())
    {
        return Ok(());
    }
    for f in &program.functions {
        for expr in f.requires.iter().chain([&f.body]).chain(&f.ensures) {
            let mut unsupported = None;
            visit_expr(expr, &mut |e| {
                if let Kind::Convert(to, _, input) = &e.kind
                    && (to.is_float() || input.ty.is_some_and(Type::is_float))
                {
                    let ty = if to.is_float() {
                        *to
                    } else {
                        input.ty.unwrap()
                    };
                    unsupported = Some(Diagnostic::new(
                        "unsupported",
                        format!(
                            "{operation} does not support floating-point conversions involving `{ty}`"
                        ),
                        e.start,
                        e.end,
                    ));
                }
            });
            if let Some(error) = unsupported {
                return Err(error);
            }
        }
    }
    Ok(())
}

pub(crate) fn visit_expr<'a>(expr: &'a Expr, visit: &mut impl FnMut(&'a Expr)) {
    visit(expr);
    match &expr.kind {
        Kind::Record(record) => {
            for field in &record.fields {
                visit_expr(&field.value, visit);
            }
            if let Some(base) = &record.base {
                visit_expr(base, visit);
            }
        }
        Kind::Field(input, _) => visit_expr(input, visit),
        Kind::Call(_, args) => {
            for arg in args {
                visit_expr(arg, visit);
            }
        }
        Kind::Binary(_, a, b) => {
            visit_expr(a, visit);
            visit_expr(b, visit);
        }
        Kind::If(c, a, b) | Kind::Slice(c, a, b) => {
            visit_expr(c, visit);
            visit_expr(a, visit);
            visit_expr(b, visit);
        }
        Kind::Not(e) | Kind::Neg(e) | Kind::Convert(_, _, e) | Kind::Construct(_, Some(e)) => {
            visit_expr(e, visit)
        }
        Kind::Match(input, arms) => {
            visit_expr(input, visit);
            for arm in arms.iter() {
                visit_expr(&arm.body, visit);
            }
        }
        _ => (),
    }
}

pub fn dependencies(function: &Function) -> BTreeSet<String> {
    let mut result = BTreeSet::new();
    calls(&function.body, &mut result);
    for expr in function.requires.iter().chain(&function.ensures) {
        calls(expr, &mut result);
    }
    if function.decreases.is_some() {
        result.remove(&function.name);
    }
    result
}

pub struct Tail<'a> {
    pub guard: &'a Expr,
    pub when: bool,
    pub base: &'a Expr,
    pub call: &'a Expr,
    pub args: &'a [Expr],
    pub measure: usize,
}

fn unsigned_measure(f: &Function) -> Option<usize> {
    let name = f.decreases.as_ref()?;
    f.params
        .iter()
        .position(|(n, t)| n == name && t.is_unsigned())
}

pub fn tail(f: &Function) -> Option<Tail<'_>> {
    let measure = unsigned_measure(f)?;
    if let Kind::If(guard, yes, no) = &f.body.kind {
        for (when, call, base) in [(true, yes, no), (false, no, yes)] {
            if let Kind::Call(callee, args) = &call.kind
                && *callee == f.name
            {
                return Some(Tail {
                    guard,
                    when,
                    base,
                    call,
                    args,
                    measure,
                });
            }
        }
    }
    None
}

fn validate_tail(f: &Function) -> Result<(), Diagnostic> {
    if f.decreases.is_none() {
        return Ok(());
    }
    let Some(t) = tail(f) else {
        if unsigned_measure(f).is_none() {
            return Err(Diagnostic::new(
                "unsupported",
                "decreases needs an unsigned integer parameter",
                f.decreases_start,
                f.header_end,
            ));
        }
        return Err(error(
            &f.body,
            "unsupported",
            "decreases needs a direct self call in one branch of the outer if",
        ));
    };
    let restricted = |ty: Type| ty.tagged() || ty == Type::String || ty.is_float();
    if f.params.iter().any(|(_, ty)| restricted(*ty)) || restricted(f.returns) {
        return Err(error(
            t.call,
            "unsupported",
            "tail calls require scalar parameters and result",
        ));
    }
    let mut names = BTreeSet::new();
    for expr in [t.guard, t.base]
        .into_iter()
        .chain(t.args)
        .chain(&f.requires)
        .chain(&f.ensures)
    {
        calls(expr, &mut names);
        if names.contains(&f.name) {
            return Err(error(
                expr,
                "unsupported",
                "only one direct self call in tail position is supported",
            ));
        }
    }
    Ok(())
}

fn acyclic(program: &Program, signatures: &Signatures) -> Result<(), Diagnostic> {
    fn visit(
        index: usize,
        program: &Program,
        signatures: &Signatures,
        states: &mut [u8],
        heights: &mut [usize],
        depth: usize,
    ) -> Result<usize, Diagnostic> {
        let function = &program.functions[index];
        if depth + heights[index] > 64 {
            return Err(error(
                &function.body,
                "unsupported",
                "recursive calls or call depth above 64 are not supported",
            ));
        }
        if states[index] == 2 {
            return Ok(heights[index]);
        }
        states[index] = 1;
        for name in dependencies(function) {
            let next = signatures.functions[&name].index;
            if states[next] == 1 {
                let mut site = &function.body;
                for expr in function
                    .requires
                    .iter()
                    .chain(&function.ensures)
                    .chain([&function.body])
                {
                    visit_calls(expr, &mut |callee, call| {
                        if callee == name {
                            site = call;
                        }
                    });
                }
                return Err(error(
                    site,
                    "unsupported",
                    format!("recursive call to `{name}` closes a cycle"),
                ));
            }
            heights[index] = heights[index]
                .max(1 + visit(next, program, signatures, states, heights, depth + 1)?);
        }
        if depth + heights[index] > 64 {
            return Err(error(
                &function.body,
                "unsupported",
                "call depth above 64 is not supported",
            ));
        }
        states[index] = 2;
        Ok(heights[index])
    }
    let mut states = vec![0; program.functions.len()];
    let mut heights = vec![0; program.functions.len()];
    for index in 0..program.functions.len() {
        visit(index, program, signatures, &mut states, &mut heights, 0)?;
    }
    Ok(())
}

pub fn validate(program: &mut Program) -> Result<(), Diagnostic> {
    typecheck(program)?;
    program.require_non_generic_functions("this operation")?;
    if let Some(record) = program.records.first() {
        return Err(Diagnostic::new(
            "unsupported",
            "this operation does not support pure records",
            record.start,
            record.start + record.name.len(),
        ));
    }
    Ok(())
}

pub fn typecheck(program: &mut Program) -> Result<(), Diagnostic> {
    typecheck_with_parameters(program, &BTreeSet::new())
}

pub(crate) fn typecheck_with_parameters(
    program: &mut Program,
    parameters: &BTreeSet<usize>,
) -> Result<(), Diagnostic> {
    let _validate = crate::profile::span("typecheck");
    let mut signatures = Signatures {
        functions: BTreeMap::new(),
        records: &program.records,
        enums: &program.enums,
        parameters,
    };
    for (index, function) in program.functions.iter().enumerate() {
        let signature = Signature {
            index,
            params: function.params.iter().map(|(_, ty)| *ty).collect(),
            returns: function.returns,
        };
        if signatures
            .functions
            .insert(function.name.clone(), signature)
            .is_some()
        {
            return Err(error(&function.body, "name", "duplicate function name"));
        }
    }
    for function in &mut program.functions {
        let mut env = BTreeMap::new();
        for (name, ty) in &function.params {
            if env.insert(name.clone(), *ty).is_some() {
                return Err(error(&function.body, "name", "duplicate parameter name"));
            }
        }
        for expr in &mut function.requires {
            typed(expr, &env, &signatures, true, Type::Bool)?;
        }
        typed(
            &mut function.body,
            &env,
            &signatures,
            false,
            function.returns,
        )?;
        env.insert("result".into(), function.returns);
        for expr in &mut function.ensures {
            typed(expr, &env, &signatures, true, Type::Bool)?;
        }
        validate_tail(function)?;
    }
    let mut names = BTreeSet::new();
    for test in &mut program.tests {
        if !names.insert(test.name.clone()) {
            return Err(error(&test.body, "name", "duplicate test name"));
        }
        typed(
            &mut test.body,
            &BTreeMap::new(),
            &signatures,
            false,
            Type::Bool,
        )?;
    }
    acyclic(program, &signatures)
}

fn convert_float(expr: &Expr, destination: Type, value: Value) -> Result<Value, Diagnostic> {
    let overflow = |input: &dyn std::fmt::Display| {
        error(
            expr,
            "conversion-range",
            format!("cannot convert {input} to `{destination}`: finite value overflows"),
        )
    };
    match (destination, value) {
        (Type::F32, Value::Number(n)) => n
            .to_f32()
            .filter(|x| x.is_finite())
            .map(|x| Value::F32(x.to_bits()))
            .ok_or_else(|| overflow(&n)),
        (Type::F64, Value::Number(n)) => n
            .to_f64()
            .filter(|x| x.is_finite())
            .map(|x| Value::F64(x.to_bits()))
            .ok_or_else(|| overflow(&n)),
        (Type::F32, Value::F64(bits)) => {
            let x = f64::from_bits(bits);
            let rounded = x as f32;
            if x.is_finite() && rounded.is_infinite() {
                return Err(overflow(&x));
            }
            Ok(Value::F32(rounded.to_bits()))
        }
        (Type::F64, Value::F32(bits)) => Ok(Value::F64(f64::from(f32::from_bits(bits)).to_bits())),
        (_, value @ (Value::F32(_) | Value::F64(_))) => Ok(value),
        _ => Err(error(expr, "type", "expected a number")),
    }
}

fn checked_number(expr: &Expr, value: BigInt, spec: bool) -> Result<Value, Diagnostic> {
    if !spec
        && let Some(ty) = expr.ty
        && let Some(max) = ty.maximum()
        && (value < ty.minimum() || value > max)
    {
        let min = ty.minimum();
        return Err(error(
            expr,
            "arithmetic",
            format!(
                "this expression evaluates to {value}, but `{ty}` can only hold values from {min} to {max}"
            ),
        ));
    }
    Ok(Value::Number(value))
}

pub fn eval(expr: &Expr, env: &Env, program: &Program, spec: bool) -> Result<Value, Diagnostic> {
    Budget::new().eval(expr, env, program, spec)
}

pub fn admitted(function: &Function, env: &Env, program: &Program) -> Result<bool, Diagnostic> {
    Budget::new().admitted(function, env, program)
}

pub fn execute(function: &Function, env: &mut Env, program: &Program) -> Result<Value, Diagnostic> {
    Budget::new().execute(function, env, program)
}

pub fn execute_if_admitted(
    function: &Function,
    inputs: &Env,
    program: &Program,
) -> Result<Option<Value>, Diagnostic> {
    let mut budget = Budget::new();
    if !budget.admitted(function, inputs, program)? {
        return Ok(None);
    }
    budget
        .execute(function, &mut inputs.clone(), program)
        .map(Some)
}

pub(crate) fn replay(function: &Function, inputs: &Env, program: &Program) -> Option<Diagnostic> {
    execute_if_admitted(function, inputs, program).err()
}

fn boolean(value: Value, expr: &Expr) -> Result<bool, Diagnostic> {
    match value {
        Value::Bool(b) => Ok(b),
        _ => Err(error(expr, "type", "expected boolean")),
    }
}

fn check_payload(expr: &Expr, ty: Type, value: &Value) -> Result<(), Diagnostic> {
    match (ty, value) {
        (Type::Bool, Value::Bool(_)) => Ok(()),
        (_, Value::Number(n)) if ty.is_integer() => {
            if n < &ty.minimum() || n > &ty.maximum().unwrap() {
                return Err(error(
                    expr,
                    "argument-range",
                    format!("payload outside {ty}"),
                ));
            }
            Ok(())
        }
        (_, _) if ty.scalar().is_some() => {
            Err(error(expr, "type", format!("expected {ty} payload")))
        }
        _ => Ok(()),
    }
}

pub fn eval_example(
    expr: &Expr,
    program: &Program,
) -> (Result<Value, Diagnostic>, Option<std::ops::Range<usize>>) {
    let mut budget = Budget::new();
    let result = budget.eval(expr, &Env::new(), program, false);
    (result, budget.failed_call)
}

fn scalar_slice<'a>(
    expr: &Expr,
    text: &'a str,
    start: u64,
    count: u64,
) -> Result<&'a str, Diagnostic> {
    let end = start.checked_add(count).ok_or_else(|| {
        error(
            expr,
            "slice-bounds",
            format!("slice start {start} plus count {count} overflows u64"),
        )
    })?;
    let outside = || {
        error(
            expr,
            "slice-bounds",
            format!(
                "scalar range {start}..{end} is out of bounds for {} scalars",
                text.chars().count()
            ),
        )
    };
    let mut chars = text.chars();
    let mut advance = |n: u64| {
        let n = usize::try_from(n).map_err(|_| outside())?;
        if n != 0 && chars.nth(n - 1).is_none() {
            return Err(outside());
        }
        Ok(text.len() - chars.as_str().len())
    };
    let first = advance(start)?;
    Ok(&text[first..advance(count)?])
}

struct Budget {
    remaining: usize,
    string_bytes: usize,
    failed_call: Option<std::ops::Range<usize>>,
}

impl Budget {
    fn new() -> Self {
        Self {
            remaining: 100_000,
            string_bytes: 1 << 20,
            failed_call: None,
        }
    }

    fn string_result(&mut self, expr: &Expr, left: &str, right: &str) -> Result<Value, Diagnostic> {
        let exhausted = || {
            error(
                expr,
                "execution-limit",
                "string result exceeds the remaining allocation budget",
            )
        };
        let bytes = left.len().checked_add(right.len()).ok_or_else(exhausted)?;
        let remaining = self.string_bytes.checked_sub(bytes).ok_or_else(exhausted)?;
        let mut result = String::new();
        result
            .try_reserve_exact(bytes)
            .map_err(|_| error(expr, "allocation", "cannot allocate string result"))?;
        result.push_str(left);
        result.push_str(right);
        self.string_bytes = remaining;
        Ok(Value::String(result))
    }

    fn eval(
        &mut self,
        expr: &Expr,
        env: &Env,
        program: &Program,
        spec: bool,
    ) -> Result<Value, Diagnostic> {
        if self.remaining == 0 {
            return Err(error(
                expr,
                "execution-limit",
                "interpreter exceeded 100000 expression evaluations",
            ));
        }
        self.remaining -= 1;
        match &expr.kind {
            Kind::Record(record) => self.eval_record(record, env, program, spec),
            Kind::Slice(input, start, count) => {
                let Value::String(text) = self.eval(input, env, program, spec)? else {
                    return Err(error(input, "type", "slice requires a string"));
                };
                let mut bound = |arg: &Expr| match self.eval(arg, env, program, spec)? {
                    Value::Number(n) => n.to_u64().ok_or_else(|| {
                        error(
                            arg,
                            "slice-bounds",
                            format!("slice bound {n} is outside u64"),
                        )
                    }),
                    _ => Err(error(arg, "type", "slice bounds must be u64")),
                };
                let slice = scalar_slice(expr, &text, bound(start)?, bound(count)?)?;
                self.string_result(expr, slice, "")
            }
            Kind::Field(input, field) => match self.eval(input, env, program, spec)? {
                Value::F32(bits) => Ok(Value::Bool(float_test(field, Type::F32)?(
                    f32::from_bits(bits).into(),
                ))),
                Value::F64(bits) => Ok(Value::Bool(float_test(field, Type::F64)?(f64::from_bits(
                    bits,
                )))),
                Value::String(s) => Ok(Value::Number(string_measure(field)?(&s).into())),
                Value::Record(_, mut fields) => fields
                    .remove(&field.name)
                    .ok_or_else(|| field.error("unknown field")),
                _ => Err(error(
                    input,
                    "type",
                    "expected a record, string, f32 or f64",
                )),
            },
            Kind::Number(n) => Ok(Value::Number(n.clone())),
            Kind::Decimal(_, bits) if expr.ty == Some(Type::F64) => Ok(Value::F64(*bits)),
            Kind::Decimal(_, bits) => Ok(Value::F32(*bits as u32)),
            Kind::Convert(destination, name, inner) => {
                let value = self.eval(inner, env, program, spec)?;
                if destination.is_float() {
                    return convert_float(expr, *destination, value);
                }
                let truncate = |x: f64| {
                    BigInt::from_f64(x).ok_or_else(|| {
                        error(
                            expr,
                            "conversion-range",
                            format!("cannot convert {x} to `{name}`: expected a finite value"),
                        )
                    })
                };
                let n = match value {
                    Value::Number(n) => n,
                    Value::F32(bits) => truncate(f32::from_bits(bits).into())?,
                    Value::F64(bits) => truncate(f64::from_bits(bits))?,
                    _ => return Err(error(inner, "type", "expected a number")),
                };
                let min = destination.minimum();
                let max = destination.maximum().unwrap();
                if n < min || n > max {
                    return Err(error(
                        expr,
                        "conversion-range",
                        format!(
                            "cannot convert {n} to `{name}`: expected {min}..={max}; check the range before converting"
                        ),
                    ));
                }
                Ok(Value::Number(n))
            }
            Kind::Neg(inner) => match self.eval(inner, env, program, spec)? {
                Value::Number(n) => checked_number(expr, -n, spec),
                Value::F32(bits) => Ok(Value::F32((-f32::from_bits(bits)).to_bits())),
                Value::F64(bits) => Ok(Value::F64((-f64::from_bits(bits)).to_bits())),
                _ => Err(error(
                    inner,
                    "type",
                    "expected a signed integer, f32 or f64",
                )),
            },
            Kind::Bool(b) => Ok(Value::Bool(*b)),
            Kind::String(s) => Ok(Value::String(s.clone())),
            Kind::Construct(case, payload) => {
                let value = if let Some(inner) = payload {
                    let v = self.eval(inner, env, program, spec)?;
                    let ty = case.payload(expr.ty.unwrap()).unwrap();
                    check_payload(inner, ty, &v)?;
                    Some(Box::new(v))
                } else {
                    None
                };
                Ok(Value::Tagged(case.clone(), value))
            }
            Kind::Match(input, arms) => {
                let Value::Tagged(case, payload) = self.eval(input, env, program, spec)? else {
                    return Err(error(input, "type", "expected tagged value"));
                };
                let ty = input.ty.unwrap();
                if ty.variants(&program.enums).nth(case.tag()).as_ref() != Some(&case)
                    || case.payload(ty).is_some() != payload.is_some()
                {
                    return Err(error(
                        input,
                        "type",
                        format!("invalid match input `{case}`"),
                    ));
                }
                let arm = &arms[case.tag()];
                let mut local = env.clone();
                if let (Some(name), Some(v)) = (&arm.binding, payload) {
                    check_payload(input, arm.payload.unwrap(), &v)?;
                    local.insert(name.clone(), *v);
                }
                self.eval(&arm.body, &local, program, spec)
            }
            Kind::Name(name) => env
                .get(name)
                .cloned()
                .ok_or_else(|| error(expr, "name", "unknown variable")),
            Kind::Not(inner) => Ok(Value::Bool(!boolean(
                self.eval(inner, env, program, spec)?,
                inner,
            )?)),
            Kind::If(c, a, b) => {
                let selected = if boolean(self.eval(c, env, program, spec)?, c)? {
                    a
                } else {
                    b
                };
                self.eval(selected, env, program, spec)
            }
            Kind::Binary(op, a, b) => {
                let lhs = self.eval(a, env, program, spec)?;
                if op == "&&" && lhs == Value::Bool(false) {
                    return Ok(Value::Bool(false));
                }
                if op == "||" && lhs == Value::Bool(true) {
                    return Ok(Value::Bool(true));
                }
                let rhs = self.eval(b, env, program, spec)?;
                if matches!(op.as_str(), "==" | "!=") {
                    let equal = match (&lhs, &rhs) {
                        (Value::F32(x), Value::F32(y)) => f32::from_bits(*x) == f32::from_bits(*y),
                        (Value::F64(x), Value::F64(y)) => f64::from_bits(*x) == f64::from_bits(*y),
                        _ => lhs == rhs,
                    };
                    return Ok(Value::Bool(if op == "==" { equal } else { !equal }));
                }
                match (lhs, rhs) {
                    (Value::F32(x), Value::F32(y)) => {
                        float_binary(expr, op, f32::from_bits(x), f32::from_bits(y), |v| {
                            Value::F32(v.to_bits())
                        })
                    }
                    (Value::F64(x), Value::F64(y)) => {
                        float_binary(expr, op, f64::from_bits(x), f64::from_bits(y), |v| {
                            Value::F64(v.to_bits())
                        })
                    }
                    (Value::String(a), Value::String(b)) if op == "+" => {
                        self.string_result(expr, &a, &b)
                    }
                    (Value::Bool(a), Value::Bool(b)) => match op.as_str() {
                        "&&" => Ok(Value::Bool(a && b)),
                        "||" => Ok(Value::Bool(a || b)),
                        _ => Err(error(expr, "type", "invalid boolean operator")),
                    },
                    (Value::Number(a), Value::Number(b)) => {
                        match op.as_str() {
                            "<" => return Ok(Value::Bool(a < b)),
                            "<=" => return Ok(Value::Bool(a <= b)),
                            ">" => return Ok(Value::Bool(a > b)),
                            ">=" => return Ok(Value::Bool(a >= b)),
                            _ => (),
                        }
                        let value = match op.as_str() {
                            "+" => a + b,
                            "-" => a - b,
                            "*" => a * b,
                            "/" if !b.is_zero() => a / b,
                            "%" if !b.is_zero() => a % b,
                            "/" | "%" => {
                                let code = if spec {
                                    "spec-arithmetic"
                                } else {
                                    "arithmetic"
                                };
                                return Err(error(
                                    expr,
                                    code,
                                    format!("the divisor in `{a} {op} {b}` is zero"),
                                ));
                            }
                            _ => return Err(error(expr, "type", "invalid numeric operator")),
                        };
                        checked_number(expr, value, spec)
                    }
                    _ => Err(error(expr, "type", "invalid operand types")),
                }
            }
            Kind::Call(name, args) => {
                let function = program.functions.iter().find(|f| f.name == *name).unwrap();
                let mut arguments = Env::new();
                for (arg, (name, ty)) in args.iter().zip(&function.params) {
                    let value = self.eval(arg, env, program, spec)?;
                    if let Value::Number(n) = &value
                        && ty
                            .maximum()
                            .is_some_and(|max| *n < ty.minimum() || *n > max)
                    {
                        return Err(error(
                            expr,
                            "argument-range",
                            "function argument is outside its declared type",
                        ));
                    }
                    arguments.insert(name.clone(), value);
                }
                if !self
                    .admitted(function, &arguments, program)
                    .inspect_err(|_| self.failed_call = Some(expr.start..expr.end))?
                {
                    return Err(error(
                        expr,
                        "precondition",
                        format!("call to `{name}` violates its precondition"),
                    ));
                }
                self.execute(function, &mut arguments, program)
                    .inspect_err(|_| self.failed_call = Some(expr.start..expr.end))
            }
        }
    }

    fn admitted(
        &mut self,
        function: &Function,
        env: &Env,
        program: &Program,
    ) -> Result<bool, Diagnostic> {
        for expr in &function.requires {
            if !boolean(self.eval(expr, env, program, true)?, expr)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn execute(
        &mut self,
        function: &Function,
        env: &mut Env,
        program: &Program,
    ) -> Result<Value, Diagnostic> {
        let (body, branch) = match &function.body.kind {
            Kind::If(guard, yes, no) => {
                let condition = boolean(self.eval(guard, env, program, false)?, guard)?;
                let selected = if condition { yes } else { no };
                (selected.as_ref(), Some((guard, condition)))
            }
            _ => (&function.body, None),
        };
        let recursion = tail(function);
        let mut steps = 0;
        let value = if let Some(t) = &recursion {
            let mut current = env.clone();
            let rank = &function.params[t.measure].0;
            let mut condition = branch.unwrap().1;
            while condition == t.when {
                let next = self.next_arguments(function, t, &current, program)?;
                if !matches!((&next[rank],&current[rank]),(Value::Number(a),Value::Number(b)) if a<b)
                {
                    return Err(error(
                        &t.args[t.measure],
                        "decreases",
                        "recursive argument must strictly decrease",
                    ));
                }
                if !self.admitted(function, &next, program)? {
                    return Err(error(
                        t.call,
                        "precondition",
                        "recursive call violates its precondition",
                    ));
                }
                current = next;
                steps += 1;
                condition = boolean(self.eval(t.guard, &current, program, false)?, t.guard)?;
            }
            self.eval(t.base, &current, program, false)?
        } else {
            self.eval(body, env, program, false)?
        };
        if let Some(t) = recursion
            && steps > 0
            && !function.ensures.is_empty()
        {
            let mut current = env.clone();
            for _ in 0..steps {
                current = self.next_arguments(function, &t, &current, program)?;
                self.check_result(function, &mut current, program, &value)?;
            }
        }
        self.check_result(function, env, program, &value)
            .map_err(|mut failure| {
                env.remove("result");
                if let Some((guard, condition)) = branch
                    && failure.code == "postcondition"
                    && failure.branch.is_none()
                {
                    failure.branch = Some(Box::new(crate::Branch {
                        guard: guard.start..guard.end,
                        condition,
                        selected: body.start..body.end,
                        result: value.clone(),
                    }));
                }
                failure
            })?;
        Ok(value)
    }

    fn next_arguments(
        &mut self,
        function: &Function,
        t: &Tail<'_>,
        current: &Env,
        program: &Program,
    ) -> Result<Env, Diagnostic> {
        function
            .params
            .iter()
            .zip(t.args)
            .map(|((name, _), arg)| Ok((name.clone(), self.eval(arg, current, program, false)?)))
            .collect()
    }

    fn check_result(
        &mut self,
        function: &Function,
        env: &mut Env,
        program: &Program,
        value: &Value,
    ) -> Result<(), Diagnostic> {
        env.insert("result".into(), value.clone());
        for expr in &function.ensures {
            if !boolean(self.eval(expr, env, program, true)?, expr)? {
                return Err(error(
                    expr,
                    "postcondition",
                    format!("postcondition of `{}` does not hold", function.name),
                ));
            }
        }
        Ok(())
    }
}

pub(crate) fn cardinality(program: &Program, ty: Type) -> Option<usize> {
    match ty {
        Type::Bool => Some(2),
        Type::U8 => Some(256),
        Type::F32 => 1usize.checked_shl(32),
        Type::F64 => 1usize.checked_shl(64),
        _ => domain::size(program, ty)?.to_usize(),
    }
}

pub(crate) fn enumerate(program: &Program, ty: Type, index: usize) -> Value {
    domain::value(program, ty, index.into())
}

pub fn verify(program: &Program, report: &mut Report) {
    let _verify = crate::profile::span("exhaustive.verify");
    if let Err(d) = program.require_non_generic_functions("exhaustive verification") {
        report.fail(d);
        return;
    }
    for function in &program.functions {
        let total = function
            .params
            .iter()
            .try_fold(1usize, |n, (_, t)| n.checked_mul(cardinality(program, *t)?));
        let Some(total) = total.filter(|n| *n <= MAX_CASES) else {
            report.functions.push(FunctionResult {
                name: function.name.clone(),
                status: "inconclusive",
                total_inputs: total.unwrap_or(usize::MAX),
                admitted_inputs: 0,
            });
            report.fail(error(
                &function.body,
                "verification-limit",
                if function.params.iter().any(|(_, ty)| *ty == Type::String) {
                    format!("`{}` has an unbounded string input; use `gilt samples` to run concrete examples", function.name)
                } else if let Some((_, ty)) = function.params.iter().find(|(_, ty)| ty.is_float()) {
                    format!("`{}` has an `{ty}` input that exceeds the {MAX_CASES}-input exhaustive verification limit; use `gilt samples` to run concrete examples", function.name)
                } else {
                    format!(
                        "`{}` exceeds the {MAX_CASES}-input exhaustive verification limit; use `gilt prove` for symbolic verification",
                        function.name
                    )
                },
            ));
            continue;
        };
        let mut result = FunctionResult {
            name: function.name.clone(),
            status: "verified",
            total_inputs: total,
            admitted_inputs: 0,
        };
        let mut env = Env::new();
        for (name, ty) in &function.params {
            let initial = enumerate(program, *ty, 0);
            env.insert(name.clone(), initial);
        }
        for index in 0..total {
            if index != 0 {
                let mut remaining = index;
                for (name, ty) in &function.params {
                    let radix = cardinality(program, *ty).unwrap();
                    let digit = remaining % radix;
                    *env.get_mut(name).unwrap() = enumerate(program, *ty, digit);
                    if digit != 0 {
                        break;
                    }
                    remaining /= radix;
                }
            }
            let mut budget = Budget::new();
            let outcome = budget
                .admitted(function, &env, program)
                .and_then(|allowed| {
                    if allowed {
                        result.admitted_inputs += 1;
                        budget.execute(function, &mut env, program)?;
                    }
                    Ok(())
                });
            if let Err(mut diagnostic) = outcome {
                if diagnostic.code == "execution-limit" {
                    result.status = "inconclusive";
                } else {
                    env.remove("result");
                    diagnostic.counterexample = Some(env);
                    result.status = "failed";
                }
                report.fail(diagnostic);
                break;
            }
        }
        if result.status == "verified" && result.admitted_inputs == 0 {
            result.status = "failed";
            report.fail(error(
                &function.body,
                "vacuous-contract",
                format!(
                    "`{}` admits no inputs; refusing vacuous verification",
                    function.name
                ),
            ));
        }
        report.functions.push(result);
    }
}

pub fn run_tests(program: &Program, report: &mut Report) {
    let _tests = crate::profile::span("test");
    crate::profile::count("tests", program.tests.len());
    for test in &program.tests {
        match eval(&test.body, &Env::new(), program, false) {
            Ok(Value::Bool(true)) => report.tests_passed += 1,
            Ok(_) => report.fail(error(
                &test.body,
                "test-failed",
                format!("test `{}` failed", test.name),
            )),
            Err(mut e) => {
                e.message = format!("test `{}`: {}", test.name, e.message);
                report.fail(e);
            }
        }
    }
}

pub fn lint(program: &Program) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for function in &program.functions {
        if function.ensures.is_empty() {
            diagnostics.push(error(&function.body, "missing-postcondition", format!("`{}` specifies no functional guarantee; verification checks runtime safety only", function.name)));
        }
        for expr in &function.ensures {
            if matches!(expr.kind, Kind::Bool(true)) {
                diagnostics.push(error(
                    expr,
                    "trivial-postcondition",
                    "`ensures true` imposes no functional guarantee",
                ));
            }
        }
    }
    diagnostics
}
