//! Experimental browser policy frontend. All integers use JavaScript BigInt.
use crate::{
    Diagnostic, engine,
    syntax::{self, Expr, Kind, Program, Type},
};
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

fn expression(e: &Expr, checked: bool) -> String {
    let js = |e: &Expr| expression(e, checked);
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
        Kind::Neg(_) => unreachable!("signed expressions cannot be exported"),
        Kind::String(_) => unreachable!("strings cannot be exported"),
        Kind::Convert(..) => unreachable!("integer conversions cannot be exported"),
        Kind::Binary(op, a, b) if matches!(a.ty, Some(Type::Record(_) | Type::Enum(_))) => {
            format!(
                "({}equal({}, {}))",
                if op == "!=" { "!" } else { "" },
                js(a),
                js(b)
            )
        }
        Kind::Binary(op, a, b) if checked && matches!(op.as_str(), "+" | "-" | "*") => {
            format!(
                "arithmetic({} {op} {}, {}n)",
                js(a),
                js(b),
                e.ty.unwrap().maximum().unwrap()
            )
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
            "f_{n}({})",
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
    } else {
        format!(
            "typeof {name} === 'bigint' && {name} >= 0n && {name} <= {}n",
            ty.maximum().expect("executable integer")
        )
    }
}

/// Call only after the full lowered program has passed the protected proof gate.
pub fn emit(program: &Program) -> Result<String, Diagnostic> {
    emit_program(program, false)
}

pub fn emit_runtime(program: &Program) -> Result<String, Diagnostic> {
    emit_program(program, true)
}

fn emit_program(program: &Program, checked: bool) -> Result<String, Diagnostic> {
    program.reject_uncompiled_integers("JavaScript export")?;
    let js = |e: &Expr| expression(e, checked);
    let _emit = crate::profile::span("web.emit");
    let mut out =
        String::from("// Experimental gilt-web output. Integer ABI: bigint, never number.\n");
    values::helpers(program, &mut out);
    if checked {
        out.push_str("function arithmetic(x,max) { if (x < 0n || x > max) throw new RangeError('arithmetic overflow'); return x; }\n");
    }
    for f in &program.functions {
        let params = f
            .params
            .iter()
            .map(|(n, _)| format!("v_{n}"))
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!("function f_{}({params}) {{\n", f.name));
        for (n, t) in &f.params {
            if matches!(t, Type::Record(_) | Type::Enum(_)) {
                out.push_str(&format!(
                    "  v_{n} = {};\n",
                    values::copy(&format!("v_{n}"), *t)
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
                js(e),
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
                values::copy("computed", f.returns)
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
                js(e),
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

fn json_fields<'a>(
    tokens: &[syntax::Token<'a>],
    it: &mut std::iter::Peekable<impl ExactSizeIterator<Item = &'a str>>,
    depth: usize,
) -> Result<serde_json::Value, String> {
    let start = tokens[tokens.len() - it.len()].start;
    if depth > 4 {
        return Err(format!("at most four nested lists at byte {start}"));
    }
    if it.next() != Some("{") {
        return Err(format!("expected json record at byte {start}"));
    }
    let mut fields = std::collections::BTreeMap::new();
    loop {
        let offset = tokens[tokens.len() - it.len()].start;
        let field = it.next().unwrap();
        if !field.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            || it.next() != Some(":")
        {
            return Err(format!("expected json field and `:` at byte {offset}"));
        }
        let optional = it.next_if_eq(&"optional").is_some();
        let nullable = it.next_if_eq(&"nullable").is_some();
        let Some(ty @ ("string" | "bool" | "u8" | "u64" | "list")) = it.next() else {
            return Err(format!(
                "expected json field type for `{field}` at byte {offset}"
            ));
        };
        let mut schema = serde_json::json!({"type":ty, "optional":optional, "nullable":nullable});
        if ty == "list" || (ty == "string" && it.peek() == Some(&"(")) {
            if it.next() != Some("(") {
                return Err(format!("expected list bound at byte {offset}"));
            }
            let limit = it
                .next()
                .and_then(|n| n.parse::<u32>().ok())
                .filter(|n| (1..=1_048_576).contains(n))
                .ok_or_else(|| format!("expected limit in 1..1048576 at byte {offset}"))?;
            schema["limit"] = limit.into();
            if ty == "list" {
                if it.next() != Some(",") {
                    return Err(format!("expected `,` before list record at byte {offset}"));
                }
                schema["fields"] = json_fields(tokens, it, depth + 1)?;
            }
            if it.next() != Some(")") {
                return Err(format!("expected `)` at byte {offset}"));
            }
        }
        if fields.insert(field, schema).is_some() {
            return Err(format!("duplicate json field `{field}` at byte {offset}"));
        }
        match it.next() {
            Some(",") => continue,
            Some("}") => break,
            _ => {
                return Err(format!(
                    "expected `,` or `}}` after `{field}` at byte {offset}"
                ));
            }
        }
    }
    Ok(serde_json::json!(fields.into_iter().collect::<Vec<_>>()))
}

fn json_field<'a>(fields: &'a serde_json::Value, name: &str) -> Option<&'a serde_json::Value> {
    fields
        .as_array()?
        .iter()
        .find(|pair| pair[0] == name)?
        .get(1)
}

pub fn view_module<'a>(
    program: &Program,
    source: &'a str,
    web_only: bool,
) -> Result<ViewModule<'a>, String> {
    let tokens = syntax::tokenize(source, false, true).map_err(|d| d.message)?;
    let mut it = tokens.iter().map(|t| t.text).peekable();
    let mut names: std::collections::BTreeSet<_> =
        program.functions.iter().map(|f| f.name.as_str()).collect();
    let mut output = String::new();
    let mut string_exports = Vec::new();
    let mut json_exports = Vec::new();
    let mut json_schemas = std::collections::BTreeMap::new();
    let mut has_form = false;
    let mut has_events = false;
    while it.peek() != Some(&"") {
        let start = tokens[tokens.len() - it.len()].start;
        let declaration = it.next();
        if !matches!(declaration, Some("view" | "string" | "json")) {
            return Err(format!(
                "expected view, string or json declaration at byte {start}"
            ));
        }
        let name = it.next().ok_or("missing view name")?;
        if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            || !names.insert(name)
            || it.next() != Some("=")
        {
            return Err(format!(
                "expected a unique view name and `=` at byte {start}"
            ));
        }
        if declaration == Some("json") {
            if !web_only {
                return Err(format!("json bindings require web only at byte {start}"));
            }
            let schema = json_fields(&tokens, &mut it, 0)?;
            if it.next() != Some(";") {
                return Err(format!("expected `;` after json record at byte {start}"));
            }
            if json_exports.is_empty() {
                output.push_str(include_str!("web/json.js"));
            }
            json_exports.push(name);
            output.push_str(&format!(
                "const json_{name} = jsonDecoder('{name}', {schema});\nexport {{ json_{name} as {name} }};\n"
            ));
            json_schemas.insert(name.to_owned(), schema);
            continue;
        }
        if declaration == Some("string") {
            if !web_only {
                return Err(format!("string bindings require web only at byte {start}"));
            }
            string_exports.push(name);
            let offset = tokens[tokens.len() - it.len()].start;
            let operation = it.next().ok_or("expected string operation")?;
            let (params, arity, strings, body) = match operation {
                "concat" => ("left, right", 2, "left, right", "return left + right;"),
                "equal" => ("left, right", 2, "left, right", "return left === right;"),
                "length" => (
                    "text",
                    1,
                    "text",
                    r#"let count = 0;
  for (const scalar of text) count++;
  return BigInt(count);"#,
                ),
                "slice" => (
                    "text, start, end",
                    3,
                    "text",
                    r#"if (typeof start !== 'bigint' || typeof end !== 'bigint')
    throw new TypeError('expected bigint scalar indices');
  if (start < 0n || end < start || end > text.length)
    throw new RangeError('invalid scalar range');
  const from = Number(start), to = Number(end);
  let index = 0, offset = 0, first = 0;
  for (const scalar of text) {
    if (index === to) break;
    offset += scalar.length;
    index++;
    if (index === from) first = offset;
  }
  if (index !== to) throw new RangeError('invalid scalar range');
  return text.slice(first, offset);"#,
                ),
                _ => {
                    return Err(format!(
                        "unknown string operation `{operation}` at byte {offset}"
                    ));
                }
            };
            if it.next() != Some(";") {
                return Err(format!(
                    "expected `;` after string declaration at byte {start}"
                ));
            }
            output.push_str(&format!(
                r#"function string_{name}({params}) {{
  if (arguments.length !== {arity}) throw new TypeError('expected argument count: {arity}');
  for (const value of [{strings}]) {{
    if (typeof value !== 'string' || /[\uD800-\uDFFF]/u.test(value))
      throw new TypeError('expected Unicode scalar string');
  }}
  {body}
}}
export {{ string_{name} as {name} }};
"#
            ));
            continue;
        }
        if it.next_if_eq(&"{").is_some() {
            if !web_only {
                return Err(format!("form views require web only at byte {start}"));
            }
            let mut fields = Vec::new();
            let mut events = Vec::new();
            let mut seen = std::collections::BTreeSet::new();
            loop {
                let offset = tokens[tokens.len() - it.len()].start;
                let field = it.next().unwrap();
                if !field.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                    || !seen.insert(field)
                    || it.next() != Some(":")
                {
                    return Err(format!(
                        "expected unique view field and `:` at byte {offset}"
                    ));
                }
                match it.next() {
                    Some(property @ ("value" | "disabled" | "text" | "status"))
                        if events.is_empty() =>
                    {
                        fields.push(serde_json::json!([field, property]));
                    }
                    Some("list") if events.is_empty() => {
                        let invalid = || {
                            format!(
                                "expected list(decoder, label) with a declared `{field}` list and required string label at byte {offset}"
                            )
                        };
                        it.next_if_eq(&"(").ok_or_else(invalid)?;
                        let decoder = it.next().ok_or_else(invalid)?;
                        it.next_if_eq(&",").ok_or_else(invalid)?;
                        let label = it.next().ok_or_else(invalid)?;
                        it.next_if_eq(&")").ok_or_else(invalid)?;
                        let schema = json_schemas.get(decoder).ok_or_else(invalid)?;
                        let list = json_field(schema, field).ok_or_else(invalid)?;
                        let text = json_field(&list["fields"], label).ok_or_else(invalid)?;
                        if text["type"] != "string"
                            || text["optional"] != false
                            || text["nullable"] != false
                        {
                            return Err(invalid());
                        }
                        fields.push(serde_json::json!([
                            field,
                            "list",
                            decoder,
                            label,
                            list["limit"],
                            text["limit"]
                        ]));
                    }
                    Some(event @ ("input" | "submit" | "click" | "cancel"))
                        if fields.is_empty() =>
                    {
                        let Some(action @ ("allow" | "prevent")) = it.next() else {
                            return Err(format!(
                                "expected `allow` or `prevent` for `{field}` at byte {offset}"
                            ));
                        };
                        events.push((field, event, action));
                    }
                    _ => {
                        return Err(format!(
                            "invalid view property for `{field}` at byte {offset}"
                        ));
                    }
                }
                match it.next() {
                    Some(",") => continue,
                    Some("}") => break,
                    _ => {
                        return Err(format!(
                            "expected `,` or `}}` after `{field}` at byte {offset}"
                        ));
                    }
                }
            }
            if it.next() != Some(";") {
                return Err(format!("expected `;` after form view at byte {start}"));
            }
            if !has_form {
                output.push_str(include_str!("web/form.js"));
                has_form = true;
            }
            let (factory, schema) = if events.is_empty() {
                ("formView", serde_json::to_string(&fields).unwrap())
            } else {
                if !has_events {
                    output.push_str(include_str!("web/events.js"));
                    has_events = true;
                }
                ("formEvents", serde_json::to_string(&events).unwrap())
            };
            output.push_str(&format!(
                "const render_{name} = {factory}({schema});\nexport {{ render_{name} as {name} }};\n"
            ));
            continue;
        }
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
        output.push_str(&format!("function render_{name}(node, ...args) {{\n  if (args.length !== {}) throw new TypeError('view argument count');\n  const result = f_{policy}(...args);\n  {action}\n  return result;\n}}\nexport {{ render_{name} as {name} }};\n",f.params.len()));
    }
    if output.is_empty() {
        return Err("expected at least one view".into());
    }
    Ok(ViewModule {
        javascript: output,
        string_exports,
        json_exports,
        json_schemas,
    })
}
