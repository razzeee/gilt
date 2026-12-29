//! Experimental browser policy frontend.
use crate::{
    Diagnostic, engine,
    syntax::{self, Expr, Kind, Program, Type},
};
mod native_json;
mod values;

pub struct Compiled {
    pub lowered: String,
    pub protected: serde_json::Value,
    /// Includes generated implementation helpers; public comparison precedes proof.
    pub verification_contracts: serde_json::Value,
    pub javascript: String,
}

pub fn compile(source: &str) -> Result<Compiled, Diagnostic> {
    let first = source
        .lines()
        .map(|line| line.split("//").next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n");
    if first.split_whitespace().next() == Some("type") {
        return crate::web_records::compile(source);
    }
    let program = parse(source)?;
    let contracts = serde_json::to_value(crate::baseline::snapshot(&program)).unwrap();
    Ok(Compiled {
        lowered: lower(&program),
        protected: contracts.clone(),
        verification_contracts: contracts,
        javascript: emit(&program)?,
    })
}

pub fn parse(source: &str) -> Result<Program, Diagnostic> {
    let mut program = syntax::parse_web(source)?;
    engine::validate(&mut program)?;
    for function in &program.functions {
        for expr in function
            .requires
            .iter()
            .chain(&function.ensures)
            .chain([&function.body])
        {
            check_expr(expr)?;
        }
    }
    Ok(program)
}

fn check_expr(expr: &Expr) -> Result<(), Diagnostic> {
    match &expr.kind {
        Kind::Binary(op, a, b) => {
            if op == "/" || op == "%" {
                return Err(Diagnostic::new(
                    "web-unsupported",
                    "division and remainder are not supported by this frontend",
                    expr.start,
                    expr.end,
                ));
            }
            check_expr(a)?;
            check_expr(b)?;
        }
        Kind::Not(a) => check_expr(a)?,
        Kind::If(a, b, c) => {
            check_expr(a)?;
            check_expr(b)?;
            check_expr(c)?;
        }
        Kind::Call(_, args) => {
            for arg in args {
                check_expr(arg)?;
            }
        }
        _ => (),
    }
    Ok(())
}

pub fn lower(program: &Program) -> String {
    let _lower = crate::profile::span("web.lower");
    let mut out = String::new();
    for f in &program.functions {
        let params = f
            .params
            .iter()
            .map(|(n, t)| format!("{n}: {t}"))
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!("fn {}({params}) -> {}\n", f.name, f.returns));
        for e in &f.requires {
            out.push_str(&format!("requires {e};\n"));
        }
        for e in &f.ensures {
            out.push_str(&format!("ensures {e};\n"));
        }
        if let Some(rank) = &f.decreases {
            out.push_str(&format!("decreases {rank};\n"));
        }
        out.push_str(&format!("{{ {} }}\n", f.body));
    }
    out
}

fn expression(e: &Expr, checked: bool, budget: &str) -> String {
    let js = |e: &Expr| expression(e, checked, budget);
    let bounded = |value: String, ty: Type| {
        format!(
            "arithmetic({value}, {}n, {}n)",
            ty.minimum(),
            ty.maximum().unwrap()
        )
    };
    match &e.kind {
        Kind::Record(record) => {
            let fields = record
                .fields
                .iter()
                .map(|f| format!("['{}']: {}", f.name, js(&f.value)))
                .collect::<Vec<_>>()
                .join(", ");
            match &record.base {
                Some(base) => format!(
                    "((changes, base) => ({{...base, ...changes}}))({{{fields}}}, {})",
                    js(base)
                ),
                None => format!("({{{fields}}})"),
            }
        }
        Kind::Field(input, field) if input.ty.is_some_and(Type::is_float) => {
            let test = match field.name.as_str() {
                "is_finite" => "Number.isFinite",
                "is_nan" => "Number.isNaN",
                "is_infinite" => "isInfinite",
                _ => unreachable!(),
            };
            format!("{test}({})", js(input))
        }
        Kind::Field(input, field) if input.ty == Some(Type::String) => {
            let measure = match field.name.as_str() {
                "scalar_count" => "scalarCount",
                "utf8_bytes" => "utf8Bytes",
                _ => unreachable!(),
            };
            format!("{measure}({})", js(input))
        }
        Kind::Field(input, field) => format!("({}).{}", js(input), field.name),
        Kind::Number(n) => format!("{n}n"),
        Kind::Bool(b) => b.to_string(),
        Kind::Name(n) => format!("v_{n}"),
        Kind::Construct(case, payload) => format!(
            "[{}, {}]",
            case.tag(),
            payload.as_deref().map_or_else(|| "0n".into(), js)
        ),
        Kind::Match(input, arms) => {
            let arm = |i: usize| {
                let body = js(&arms[i].body);
                match &arms[i].binding {
                    Some(n) => format!("((v_{n}) => {body})(pair[1])"),
                    None => body,
                }
            };
            let cases = (0..arms.len())
                .map(|i| format!("case {i}: return {};", arm(i)))
                .collect::<String>();
            format!(
                "((pair) => {{ switch(pair[0]) {{ {cases} }} }})({})",
                js(input)
            )
        }
        Kind::Not(a) => format!("(!{})", js(a)),
        Kind::Neg(a) => {
            let negated = format!("(-({}))", js(a));
            if checked && !e.ty.unwrap().is_float() {
                bounded(negated, e.ty.unwrap())
            } else {
                negated
            }
        }
        Kind::Decimal(_, bits) if e.ty == Some(Type::F32) => {
            format!("{:?}", f64::from(f32::from_bits(*bits as u32)))
        }
        Kind::Decimal(_, bits) => format!("{:?}", f64::from_bits(*bits)),
        Kind::String(s) => serde_json::to_string(s).unwrap(),
        Kind::Slice(input, start, count) => {
            format!(
                "scalarSlice(reserve, {}, {}, {})",
                js(input),
                js(start),
                js(count)
            )
        }
        Kind::Convert(ty, _, a) if a.ty.is_some_and(Type::is_float) => format!(
            "readingByte({}, {}, {})",
            js(a),
            ty.minimum(),
            ty.maximum().unwrap()
        ),
        Kind::Convert(ty, _, a) => bounded(js(a), *ty),
        Kind::Binary(op, a, b) if matches!(a.ty, Some(Type::Record(_) | Type::Enum(_))) => {
            format!(
                "({}equal({}, {}))",
                if op == "!=" { "!" } else { "" },
                js(a),
                js(b)
            )
        }
        Kind::Binary(_, a, b) if e.ty == Some(Type::String) => {
            format!("concatStrings(reserve, {}, {})", js(a), js(b))
        }
        Kind::Binary(op, a, b) if e.ty == Some(Type::F32) => {
            format!("round32({} {op} {})", js(a), js(b))
        }
        Kind::Binary(op, a, b) if e.ty == Some(Type::F64) => {
            format!("({} {op} {})", js(a), js(b))
        }
        Kind::Binary(op, a, b) if checked && matches!(op.as_str(), "+" | "-" | "*" | "/" | "%") => {
            bounded(format!("{} {op} {}", js(a), js(b)), e.ty.unwrap())
        }
        Kind::Binary(op, a, b) => format!(
            "({} {} {})",
            js(a),
            match op.as_str() {
                "==" => "===",
                "!=" => "!==",
                _ => op,
            },
            js(b)
        ),
        Kind::If(c, a, b) => format!("({} ? {} : {})", js(c), js(a), js(b)),
        Kind::Call(n, args) => format!(
            "g_{n}({budget}{})",
            args.iter().map(js).collect::<Vec<_>>().join(", ")
        ),
    }
}

fn domain(name: &str, ty: Type) -> String {
    if let Some([(_, a), (_, b)]) = ty.cases() {
        let payload = format!("{name}[1]");
        let check = |t: Option<Type>| {
            t.map_or_else(|| format!("{payload} === 0n"), |t| domain(&payload, t))
        };
        format!(
            "Array.isArray({name}) && {name}.length === 2 && (({name}[0] === 0 && {}) || ({name}[0] === 1 && {}))",
            check(a),
            check(b)
        )
    } else if ty == Type::Bool {
        format!("typeof {name} === 'boolean'")
    } else if ty == Type::F32 {
        format!("typeof {name} === 'number' && Object.is(round32({name}), {name})")
    } else if ty == Type::F64 {
        format!("typeof {name} === 'number'")
    } else if ty == Type::String {
        format!("isScalarString({name})")
    } else {
        format!(
            "typeof {name} === 'bigint' && {name} >= {}n && {name} <= {}n",
            ty.minimum(),
            ty.maximum().expect("executable integer")
        )
    }
}

/// Call only after the full lowered program has passed the protected proof gate.
pub fn emit(program: &Program) -> Result<String, Diagnostic> {
    emit_runtime(program)
}

pub fn emit_runtime(program: &Program) -> Result<String, Diagnostic> {
    let _emit = crate::profile::span("web.emit");
    let mut out = String::new();
    if program.first_f32.is_some() || program.first_f64.is_some() {
        if let Some(expr) = engine::unsupported_float_conversion(program)
            && let Kind::Convert(to, _, input) = &expr.kind
        {
            return Err(Diagnostic::new(
                "unsupported",
                format!(
                    "JavaScript export does not support conversion from `{}` to `{to}`",
                    input.ty.unwrap()
                ),
                expr.start,
                expr.end,
            ));
        }
        out.push_str(include_str!("web/float.js"));
        if program.first_f32.is_some() {
            out.push_str(include_str!("web/f32.js"));
        }
    }
    values::helpers(program, &mut out);
    let (budget, fresh) = if program.first_string.is_some() {
        out.push_str(include_str!("web/string.js"));
        ("reserve, ", "stringBudget(), ")
    } else {
        ("", "")
    };
    let js = |e: &Expr| expression(e, true, budget);
    out.push_str("function arithmetic(x,min,max) { if (x < min || x > max) throw new RangeError('arithmetic overflow'); return x; }\n");
    for f in &program.functions {
        let params = f
            .params
            .iter()
            .map(|(n, _)| format!("v_{n}"))
            .collect::<Vec<_>>()
            .join(", ");
        let args = f
            .params
            .iter()
            .map(|(n, t)| values::boundary(&format!("v_{n}"), *t, "readNumber"))
            .collect::<Vec<_>>()
            .join(", ");
        let call = values::boundary(&format!("g_{}({fresh}{args})", f.name), f.returns, "Number");
        out.push_str(&format!(
            "function f_{}({params}) {{ return {call}; }}\nfunction g_{}({budget}{params}) {{\n",
            f.name, f.name
        ));
        for (n, t) in &f.params {
            if matches!(t, Type::Record(_) | Type::Enum(_)) {
                out.push_str(&format!(
                    "  v_{n} = {};\n",
                    values::boundary(&format!("v_{n}"), *t, "identity")
                ));
                continue;
            }
            if t.cases().is_some() {
                out.push_str(&format!("  if (Array.isArray(v_{n}) && v_{n}.length === 2) v_{n} = [v_{n}[0], v_{n}[1]];\n"));
            }
            out.push_str(&format!(
                "  if (!({})) throw new TypeError('invalid argument: {n}');\n",
                domain(&format!("v_{n}"), *t)
            ));
        }
        for e in &f.requires {
            out.push_str(&format!(
                "  if (!({})) throw new RangeError('precondition: {}');\n",
                expression(e, false, budget),
                f.name
            ));
        }
        let composite = matches!(f.returns, Type::Record(_) | Type::Enum(_));
        let result = if composite { "computed" } else { "v_result" };
        if let Some(t) = engine::tail(f) {
            out.push_str(&format!(
                "  const {result} = (({params}) => {{\n    while ({}({})) {{\n",
                if t.when { "" } else { "!" },
                js(t.guard)
            ));
            for (j, arg) in t.args.iter().enumerate() {
                out.push_str(&format!("      const next{j} = {};\n", js(arg)));
            }
            out.push_str(&format!(
                "      if (next{} >= v_{}) throw new RangeError('decreases');\n",
                t.measure, f.params[t.measure].0
            ));
            for (j, (name, _)) in f.params.iter().enumerate() {
                out.push_str(&format!("      v_{name} = next{j};\n"));
            }
            out.push_str(&format!(
                "    }}\n    return {};\n  }})({params});\n",
                js(t.base)
            ));
        } else {
            out.push_str(&format!("  const {result} = {};\n", js(&f.body)));
        }
        if composite {
            out.push_str(&format!(
                "  const v_result = {};\n",
                values::boundary("computed", f.returns, "identity")
            ));
        } else {
            out.push_str(&format!(
                "  if (!({})) throw new RangeError('invalid result');\n",
                domain("v_result", f.returns)
            ));
        }
        for e in &f.ensures {
            out.push_str(&format!(
                "  if (!({})) throw new Error('postcondition: {}');\n",
                expression(e, false, budget),
                f.name
            ));
        }
        out.push_str(&format!(
            "  return v_result;\n}}\nexport {{ f_{} as {} }};\n",
            f.name, f.name
        ));
    }
    Ok(out)
}

pub fn views(program: &Program, source: &str) -> Result<String, String> {
    Ok(view_module(program, source, true)?.javascript)
}

pub struct ViewModule<'a> {
    pub javascript: String,
    pub string_exports: Vec<&'a str>,
    pub json_exports: Vec<&'a str>,
    pub json_schemas: std::collections::BTreeMap<String, serde_json::Value>,
}

struct ViewTokens<'a> {
    tokens: std::vec::IntoIter<syntax::Token<'a>>,
    current: syntax::Token<'a>,
}

impl<'a> ViewTokens<'a> {
    fn next(&mut self) -> Option<&'a str> {
        self.current = self.tokens.next()?;
        Some(self.current.text)
    }

    fn peek(&self) -> Option<&'a str> {
        self.tokens.as_slice().first().map(|t| t.text)
    }

    fn next_if_eq(&mut self, text: &str) -> Option<&'a str> {
        if self.peek() == Some(text) {
            self.next()
        } else {
            None
        }
    }

    fn field(
        &mut self,
        kind: &str,
        duplicate: impl FnOnce(&'a str) -> bool,
    ) -> Result<&'a str, String> {
        if let Some(field) = self.next()
            && field.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        {
            if duplicate(field) {
                return Err(format!("duplicate {kind} field `{field}`"));
            }
            if self.next() == Some(":") {
                return Ok(field);
            }
        }
        Err(format!("expected {kind} field and `:`"))
    }

    fn end_record(&mut self, field: &str) -> Result<bool, String> {
        match self.next() {
            Some(",") => Ok(false),
            Some("}") => Ok(true),
            _ => Err(format!("expected `,` or `}}` after `{field}`")),
        }
    }
}

fn string_binding(it: &mut ViewTokens<'_>, name: &str) -> Result<String, String> {
    let operation = it.next().ok_or("expected string operation")?;
    let (params, arity, strings, body) = match operation {
        "concat" => (
            "left, right",
            2,
            "left, right",
            "return concatStrings(stringBudget(), left, right);",
        ),
        "equal" => ("left, right", 2, "left, right", "return left === right;"),
        "length" => ("text", 1, "text", "return scalarCount(text);"),
        "slice" => (
            "text, start, end",
            3,
            "text",
            r#"if (typeof start !== 'bigint' || typeof end !== 'bigint')
    throw new TypeError('expected bigint scalar indices');
  return scalarSlice(stringBudget(), text, start, end - start);"#,
        ),
        _ => {
            return Err(format!("unknown string operation `{operation}`"));
        }
    };
    if it.next() != Some(";") {
        return Err("expected `;` after string declaration".into());
    }
    Ok(format!(
        r#"function string_{name}({params}) {{
  if (arguments.length !== {arity}) throw new TypeError('expected argument count: {arity}');
  for (const value of [{strings}]) {{
    if (!isScalarString(value))
      throw new TypeError('expected Unicode scalar string');
  }}
  {body}
}}
export {{ string_{name} as {name} }};
"#
    ))
}

#[derive(serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(transparent)]
struct JsonFields(Vec<(String, JsonField)>);

#[derive(serde::Serialize, serde::Deserialize, PartialEq)]
struct JsonField {
    #[serde(rename = "type")]
    kind: String,
    optional: bool,
    nullable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    limit: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fields: Option<JsonFields>,
}

impl JsonFields {
    fn get(&self, name: &str) -> Option<&JsonField> {
        let index = self
            .0
            .binary_search_by(|(key, _)| key.as_str().cmp(name))
            .ok()?;
        Some(&self.0[index].1)
    }

    fn list_label(&self, name: &str, label: &str) -> Option<(u32, Option<u32>)> {
        let list = self.get(name)?;
        let text = list.fields.as_ref()?.get(label)?;
        if text.kind != "string" || text.optional || text.nullable {
            return None;
        }
        Some((list.limit?, text.limit))
    }

    fn difference(&self, path: &str, actual: &Self) -> Option<String> {
        for (name, expected) in &self.0 {
            let path = format!("{path}.{name}");
            let Some(found) = actual.get(name) else {
                return Some(format!("{path}: missing field"));
            };
            if expected == found {
                continue;
            }
            if expected.kind != found.kind {
                return Some(format!(
                    "{path}.type: expected {}, found {}",
                    expected.kind, found.kind
                ));
            }
            if expected.optional != found.optional {
                return Some(format!(
                    "{path}.optional: expected {}, found {}",
                    expected.optional, found.optional
                ));
            }
            if expected.nullable != found.nullable {
                return Some(format!(
                    "{path}.nullable: expected {}, found {}",
                    expected.nullable, found.nullable
                ));
            }
            if expected.limit != found.limit {
                let limit =
                    |n: Option<u32>| n.map_or_else(|| "unbounded".to_owned(), |n| n.to_string());
                return Some(format!(
                    "{path}.limit: expected {}, found {}",
                    limit(expected.limit),
                    limit(found.limit)
                ));
            }
            return expected
                .fields
                .as_ref()?
                .difference(&format!("{path}[]"), found.fields.as_ref()?);
        }
        actual
            .0
            .iter()
            .find(|(key, _)| self.get(key).is_none())
            .map(|(key, _)| format!("{path}.{key}: added field"))
    }
}

impl ViewModule<'_> {
    pub fn check_json_schemas(
        &self,
        reviewed: &std::collections::BTreeMap<String, serde_json::Value>,
    ) -> Result<(), String> {
        for (name, schema) in reviewed {
            let Some(actual) = self.json_schemas.get(name) else {
                return Err(format!("missing JSON decoder `{name}`"));
            };
            if actual != schema {
                use serde::Deserialize;
                let detail = JsonFields::deserialize(schema)
                    .ok()
                    .and_then(|expected| {
                        expected.difference(name, &JsonFields::deserialize(actual).ok()?)
                    })
                    .unwrap_or_else(|| format!("JSON decoder `{name}` changed"));
                return Err(detail);
            }
        }
        for name in self.json_schemas.keys() {
            if !reviewed.contains_key(name) {
                return Err(format!("added JSON decoder `{name}`"));
            }
        }
        Ok(())
    }
}

fn json_fields(
    it: &mut ViewTokens<'_>,
    depth: usize,
    native_path: Option<&str>,
) -> Result<JsonFields, String> {
    if depth > 4 {
        return Err("at most four nested lists".to_owned());
    }
    if it.next() != Some("{") {
        return Err("expected json record".to_owned());
    }
    let mut fields = std::collections::BTreeMap::new();
    loop {
        if let Some(path) = native_path
            && let Some(key) = it.peek()
            && key.len() > 253
        {
            it.next();
            return Err(format!(
                "{path}.{key}: native JSON field names must fit in 253 bytes"
            ));
        }
        let field = it.field("json", |name| fields.contains_key(name))?;
        let optional = it.next_if_eq("optional").is_some();
        let nullable = it.next_if_eq("nullable").is_some();
        let Some(ty @ ("string" | "bool" | "u8" | "u64" | "list")) = it.next() else {
            return Err(format!("expected json field type for `{field}`"));
        };
        let mut schema = JsonField {
            kind: ty.to_owned(),
            optional,
            nullable,
            limit: None,
            fields: None,
        };
        if ty == "list" || (ty == "string" && it.peek() == Some("(")) {
            if it.next() != Some("(") {
                return Err("expected list bound".to_owned());
            }
            let limit = it
                .next()
                .and_then(|n| n.parse::<u32>().ok())
                .filter(|n| (1..=1_048_576).contains(n))
                .ok_or_else(|| "expected limit in 1..1048576".to_owned())?;
            schema.limit = Some(limit);
            if ty == "list" {
                if it.next() != Some(",") {
                    return Err("expected `,` before list record".to_owned());
                }
                let path = native_path.map(|parent| format!("{parent}.{field}"));
                schema.fields = Some(json_fields(it, depth + 1, path.as_deref())?);
            }
            if it.next() != Some(")") {
                return Err("expected `)`".to_owned());
            }
        }
        fields.insert(field.to_owned(), schema);
        if it.end_record(field)? {
            break;
        }
    }
    Ok(JsonFields(fields.into_iter().collect()))
}

pub fn view_module<'a>(
    program: &Program,
    source: &'a str,
    web_only: bool,
) -> Result<ViewModule<'a>, String> {
    parse_view_module(program, source, web_only)
        .map_err(|d| format!("{} at byte {}..{}", d.message, d.start, d.end))
}

pub fn parse_view_module<'a>(
    program: &Program,
    source: &'a str,
    web_only: bool,
) -> Result<ViewModule<'a>, Diagnostic> {
    parse_bindings(
        program,
        source,
        if web_only {
            BindingTarget::Web
        } else {
            BindingTarget::Mixed
        },
    )
}

#[derive(Clone, Copy, PartialEq)]
enum BindingTarget {
    Web,
    Mixed,
    NativeJson,
}

pub fn native_json_module<'a>(
    program: &Program,
    source: &'a str,
) -> Result<ViewModule<'a>, Diagnostic> {
    parse_bindings(program, source, BindingTarget::NativeJson)
}

fn parse_bindings<'a>(
    program: &Program,
    source: &'a str,
    target: BindingTarget,
) -> Result<ViewModule<'a>, Diagnostic> {
    let tokens = syntax::tokenize(source, false, true)?;
    let mut it = ViewTokens {
        tokens: tokens.into_iter(),
        current: syntax::Token { text: "", start: 0 },
    };
    declarations(program, &mut it, target).map_err(|message| {
        let token = it.current;
        Diagnostic::new(
            "syntax",
            message,
            token.start,
            token.start + token.text.len(),
        )
    })
}

fn declarations<'a>(
    program: &Program,
    it: &mut ViewTokens<'a>,
    target: BindingTarget,
) -> Result<ViewModule<'a>, String> {
    let mut names: std::collections::BTreeSet<_> =
        program.functions.iter().map(|f| f.name.as_str()).collect();
    let mut output = String::new();
    let mut string_exports = Vec::new();
    let mut json_exports = Vec::new();
    let mut json_schemas = std::collections::BTreeMap::new();
    let mut has_form = false;
    let mut has_events = false;
    while it.peek() != Some("") {
        let declaration = it.next();
        if target == BindingTarget::NativeJson && declaration != Some("json") {
            return Err("native C bindings require json declarations".into());
        }
        if !matches!(declaration, Some("view" | "string" | "json")) {
            return Err("expected view, string or json declaration".into());
        }
        let name = it.next().ok_or("missing view name")?;
        if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            || !names.insert(name)
            || it.next() != Some("=")
        {
            return Err("expected a unique view name and `=`".into());
        }
        if declaration == Some("json") {
            if target == BindingTarget::Mixed {
                return Err("json bindings require web only".to_owned());
            }
            let schema = json_fields(it, 0, (target == BindingTarget::NativeJson).then_some(name))?;
            if it.next() != Some(";") {
                return Err("expected `;` after json record".to_owned());
            }
            if target != BindingTarget::NativeJson {
                if json_exports.is_empty() {
                    output.push_str(include_str!("web/json.js"));
                }
                let encoded = serde_json::to_value(&schema).unwrap();
                output.push_str(&format!(
                    "const json_{name} = jsonDecoder('{name}', {encoded});\nexport {{ json_{name} as {name} }};\n"
                ));
            }
            json_exports.push(name);
            json_schemas.insert(name.to_owned(), schema);
            continue;
        }
        if declaration == Some("string") {
            if target != BindingTarget::Web {
                return Err("string bindings require web only".to_owned());
            }
            string_exports.push(name);
            output.push_str(&string_binding(it, name)?);
            continue;
        }
        if it.next_if_eq("{").is_some() {
            if target != BindingTarget::Web {
                return Err("form views require web only".to_owned());
            }
            let (factory, schema) = form_binding(it, &json_schemas)?;
            if !has_form {
                output.push_str(include_str!("web/form.js"));
                has_form = true;
            }
            if factory == "formEvents" && !has_events {
                output.push_str(include_str!("web/events.js"));
                has_events = true;
            }
            output.push_str(&format!(
                "const render_{name} = {factory}({schema});\nexport {{ render_{name} as {name} }};\n"
            ));
            continue;
        }
        output.push_str(&policy_binding(program, it, name)?);
    }
    if output.is_empty() && json_exports.is_empty() {
        return Err("expected at least one view".into());
    }
    if program.first_string.is_none() && (has_form || !string_exports.is_empty()) {
        output.push_str(include_str!("web/string.js"));
    }
    Ok(ViewModule {
        javascript: output,
        string_exports,
        json_exports,
        json_schemas: json_schemas
            .into_iter()
            .map(|(name, schema)| (name, serde_json::to_value(schema).unwrap()))
            .collect(),
    })
}

fn form_binding(
    it: &mut ViewTokens<'_>,
    json_schemas: &std::collections::BTreeMap<String, JsonFields>,
) -> Result<(&'static str, String), String> {
    let mut fields = Vec::new();
    let mut events = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    loop {
        let field = it.field("view", |name| !seen.insert(name))?;
        match it.next() {
            Some(property @ ("value" | "disabled" | "text" | "status")) if events.is_empty() => {
                fields.push(serde_json::json!([field, property]));
            }
            Some("list") if events.is_empty() => {
                let invalid = || {
                    format!(
                        "expected list(decoder, label) with a declared `{field}` list and required string label"
                    )
                };
                it.next_if_eq("(").ok_or_else(invalid)?;
                let decoder = it.next().ok_or_else(invalid)?;
                it.next_if_eq(",").ok_or_else(invalid)?;
                let label = it.next().ok_or_else(invalid)?;
                it.next_if_eq(")").ok_or_else(invalid)?;
                let schema = json_schemas.get(decoder).ok_or_else(invalid)?;
                let (limit, label_limit) = schema.list_label(field, label).ok_or_else(invalid)?;
                fields.push(serde_json::json!([
                    field,
                    "list",
                    {"decoder":decoder, "label":label, "limit":limit, "labelLimit":label_limit}
                ]));
            }
            Some(event @ ("input" | "submit" | "click" | "cancel")) if fields.is_empty() => {
                let Some(action @ ("allow" | "prevent")) = it.next() else {
                    return Err(format!("expected `allow` or `prevent` for `{field}`"));
                };
                if event == "input" && action == "prevent" {
                    return Err(format!("input events require `allow` for `{field}`"));
                }
                events.push((field, event, action));
            }
            _ => {
                return Err(format!("invalid view property for `{field}`"));
            }
        }
        if it.end_record(field)? {
            break;
        }
    }
    if it.next() != Some(";") {
        return Err("expected `;` after form view".to_owned());
    }
    if events.is_empty() {
        Ok(("formView", serde_json::to_string(&fields).unwrap()))
    } else {
        Ok(("formEvents", serde_json::to_string(&events).unwrap()))
    }
}

fn policy_binding(
    program: &Program,
    it: &mut ViewTokens<'_>,
    name: &str,
) -> Result<String, String> {
    let policy = it.next().ok_or("expected policy")?;
    let f = program
        .functions
        .iter()
        .find(|f| f.name == policy)
        .ok_or_else(|| format!("unknown view policy: {policy}"))?;
    let property = it.next().ok_or("expected property")?;
    let action = match (property, f.returns) {
        ("hidden", Type::Bool) => "node.hidden = result;".to_owned(),
        ("aria_pressed", Type::Bool) => {
            "node.setAttribute('aria-pressed', String(result));".to_owned()
        }
        ("text" | "aria_sort", Type::U8 | Type::Bool) => {
            if it.next() != Some("[") {
                return Err("expected view labels".into());
            }
            let mut labels = Vec::new();
            loop {
                let label = it
                    .next()
                    .and_then(|s| s.strip_prefix('"'))
                    .and_then(|s| s.strip_suffix('"'))
                    .ok_or("expected a quoted view label")?;
                if property == "aria_sort"
                    && !matches!(label, "" | "ascending" | "descending" | "other" | "none")
                {
                    return Err("invalid aria-sort value".into());
                }
                labels.push(label);
                match it.next() {
                    Some("]") => break,
                    Some(",") => (),
                    _ => return Err("expected `,` or `]`".into()),
                }
            }
            if (f.returns == Type::Bool && labels.len() != 2) || labels.len() > 256 {
                return Err("invalid view label count".into());
            }
            let values = serde_json::to_string(&labels)
                .unwrap()
                .replace('<', "\\u003c");
            let assign = if property == "text" {
                "node.textContent = value;"
            } else {
                "if (value) node.setAttribute('aria-sort', value); else node.removeAttribute('aria-sort');"
            };
            format!(
                "const value = {values}[Number(result)];\n  if (value === undefined) throw new RangeError('missing view label');\n  {assign}"
            )
        }
        _ => {
            return Err(format!(
                "invalid view property `{property}` for {}",
                f.returns
            ));
        }
    };
    if it.next() != Some(";") {
        return Err("expected `;` after view".into());
    }
    Ok(format!(
        "function render_{name}(node, ...args) {{\n  if (args.length !== {}) throw new TypeError('view argument count');\n  const result = f_{policy}(...args);\n  {action}\n  return result;\n}}\nexport {{ render_{name} as {name} }};\n",
        f.params.len()
    ))
}
