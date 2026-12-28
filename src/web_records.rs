//! Bounded flat immutable records lowered to scalar projections plus a protected
//! relational postcondition and a witness checked by the existing verifier.
use crate::{Diagnostic, baseline, web};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Serialize)]
struct Record {
    name: String,
    fields: Vec<(String, String)>,
}

#[derive(Clone, Serialize)]
struct Signature {
    name: String,
    params: Vec<(String, String)>,
    returns: String,
}

struct Function {
    signature: Signature,
    requires: Vec<Vec<String>>,
    ensures: Vec<Vec<String>>,
    fields: BTreeMap<String, Vec<String>>,
    bindings: Vec<Binding>,
}

struct Binding {
    name: String,
    annotation: Option<String>,
    initializer: Vec<String>,
}

fn error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::new("web-record", message, 0, 0)
}

fn tokens(source: &str) -> Result<Vec<String>, Diagnostic> {
    let mut out = Vec::new();
    let mut rest = source;
    while !rest.is_empty() {
        if rest.starts_with("//") {
            rest = rest.find('\n').map(|i| &rest[i..]).unwrap_or("");
            continue;
        }
        let c = rest.as_bytes()[0];
        if c.is_ascii_whitespace() {
            rest = &rest[1..];
            continue;
        }
        let len = if c.is_ascii_alphanumeric() || c == b'_' {
            rest.bytes()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == b'_')
                .count()
        } else if ["===", "!=="].iter().any(|op| rest.starts_with(op)) {
            3
        } else if ["&&", "||", "<=", ">="]
            .iter()
            .any(|op| rest.starts_with(op))
        {
            2
        } else if b"{}():;,.=!?+-*<>".contains(&c) {
            1
        } else {
            return Err(error("unsupported record syntax"));
        };
        out.push(rest[..len].into());
        rest = &rest[len..];
    }
    Ok(out)
}

struct Parser {
    tokens: Vec<String>,
    at: usize,
}
impl Parser {
    fn peek(&self) -> &str {
        self.tokens.get(self.at).map(String::as_str).unwrap_or("")
    }
    fn take(&mut self) -> Result<String, Diagnostic> {
        let value = self
            .tokens
            .get(self.at)
            .ok_or_else(|| error("unexpected end of source"))?
            .clone();
        self.at += 1;
        Ok(value)
    }
    fn expect(&mut self, expected: &str) -> Result<(), Diagnostic> {
        if self.take()? != expected {
            return Err(error(format!("expected `{expected}`")));
        }
        Ok(())
    }
    fn name(&mut self) -> Result<String, Diagnostic> {
        let n = self.take()?;
        if !n.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            || !n.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
            || n.contains("__")
            || [
                "result", "return", "export", "function", "type", "requires", "ensures", "true",
                "false", "u8", "u64", "boolean", "const", "let",
            ]
            .contains(&n.as_str())
        {
            return Err(error(
                "expected nonreserved identifier (double underscores are compiler-reserved)",
            ));
        }
        Ok(n)
    }
    fn expression(&mut self, ends: &[&str]) -> Result<Vec<String>, Diagnostic> {
        let mut out = Vec::new();
        let mut depth = 0usize;
        while depth != 0 || !ends.contains(&self.peek()) {
            let t = self.take()?;
            if t == "(" {
                depth += 1;
            }
            if t == ")" {
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| error("unbalanced expression"))?;
            }
            if depth > 128 {
                return Err(error("expression nesting exceeds 128"));
            }
            out.push(t);
        }
        if out.is_empty() {
            return Err(error("empty expression"));
        }
        Ok(out)
    }
}

fn primitive(t: &str) -> bool {
    ["u8", "u64", "boolean"].contains(&t)
}

fn flatten(
    params: &[(String, String)],
    records: &BTreeMap<String, Record>,
) -> Result<Vec<(String, String)>, Diagnostic> {
    let mut flat = Vec::new();
    for (name, ty) in params {
        if primitive(ty) {
            flat.push((name.clone(), ty.clone()));
        } else {
            for (field, ty) in &records
                .get(ty)
                .ok_or_else(|| error(format!("unknown record `{ty}`")))?
                .fields
            {
                flat.push((format!("{name}__{field}"), ty.clone()));
            }
        }
    }
    Ok(flat)
}

fn expr(tokens: &[String], allowed: &BTreeSet<String>) -> Result<String, Diagnostic> {
    bound_expr(tokens, allowed, &BTreeMap::new())
}

fn bound_expr(
    tokens: &[String],
    allowed: &BTreeSet<String>,
    bindings: &BTreeMap<String, String>,
) -> Result<String, Diagnostic> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let mut t = tokens[i].clone();
        if t.contains("__") {
            return Err(error("double underscores are compiler-reserved"));
        }
        if tokens.get(i + 1).is_some_and(|x| x == ".") {
            let field = tokens.get(i + 2).ok_or_else(|| error("missing field"))?;
            t = format!("{t}__{field}");
            i += 2;
        }
        if let Some(replacement) = bindings.get(&t) {
            if tokens.get(i + 1).is_some_and(|x| x == "(") {
                return Err(error("scalar bindings are not callable"));
            }
            out.push(replacement.clone());
            i += 1;
            continue;
        }
        if t.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            && t != "true"
            && t != "false"
            && !allowed.contains(&t)
        {
            return Err(error(format!(
                "unknown value `{t}`; records support field expressions, not calls"
            )));
        }
        if tokens.get(i + 1).is_some_and(|x| x == "(") && allowed.contains(&t) {
            return Err(error("calls are not supported in record expressions"));
        }
        out.push(t);
        i += 1;
    }
    Ok(out.join(" "))
}

pub fn compile(source: &str) -> Result<web::Compiled, Diagnostic> {
    let parse = crate::profile::span("web.records.parse");
    let mut p = Parser {
        tokens: tokens(source)?,
        at: 0,
    };
    let mut records = BTreeMap::new();
    while p.peek() == "type" {
        p.take()?;
        let name = p.name()?;
        p.expect("=")?;
        p.expect("{")?;
        let mut fields = Vec::new();
        let mut seen = BTreeSet::new();
        while p.peek() != "}" {
            let field = p.name()?;
            p.expect(":")?;
            let ty = p.take()?;
            p.expect(";")?;
            if !primitive(&ty) || !seen.insert(field.clone()) {
                return Err(error("record fields must be unique scalar fields"));
            }
            fields.push((field, ty));
        }
        p.expect("}")?;
        p.expect(";")?;
        if fields.is_empty() || fields.len() > 16 {
            return Err(error("records require 1..16 fields"));
        }
        if records
            .insert(name.clone(), Record { name, fields })
            .is_some()
        {
            return Err(error("duplicate record"));
        }
    }
    let mut functions = Vec::new();
    let mut seen = BTreeSet::new();
    while !p.peek().is_empty() {
        p.expect("export")?;
        p.expect("function")?;
        let name = p.name()?;
        if !seen.insert(name.clone()) {
            return Err(error("duplicate function"));
        }
        p.expect("(")?;
        let mut params = Vec::new();
        let mut names = BTreeSet::new();
        while p.peek() != ")" {
            let n = p.name()?;
            p.expect(":")?;
            let t = p.take()?;
            if !names.insert(n.clone()) {
                return Err(error("duplicate parameter"));
            }
            params.push((n, t));
            if p.peek() != "," {
                break;
            }
            p.take()?;
        }
        p.expect(")")?;
        p.expect(":")?;
        let returns = p.take()?;
        let record = records
            .get(&returns)
            .ok_or_else(|| error("record functions must return a declared record"))?;
        p.expect("{")?;
        let mut requires = Vec::new();
        let mut ensures = Vec::new();
        while p.peek() == "requires" || p.peek() == "ensures" {
            let is_requires = p.take()? == "requires";
            p.expect("(")?;
            let e = p.expression(&[")"])?;
            p.expect(")")?;
            p.expect(";")?;
            if is_requires {
                requires.push(e);
            } else {
                ensures.push(e);
            }
        }
        let mut bindings = Vec::new();
        while p.peek() == "const" {
            p.take()?;
            let name = p.name()?;
            if !names.insert(name.clone()) {
                return Err(error(
                    "bindings cannot shadow parameters or earlier bindings",
                ));
            }
            let annotation = if p.peek() == ":" {
                p.take()?;
                let ty = p.take()?;
                if !primitive(&ty) {
                    return Err(error("bindings must have scalar types"));
                }
                Some(ty)
            } else {
                None
            };
            p.expect("=")?;
            let initializer = p.expression(&[";"])?;
            p.expect(";")?;
            bindings.push(Binding {
                name,
                annotation,
                initializer,
            });
            if bindings.len() > 16 {
                return Err(error("at most 16 scalar bindings per function"));
            }
        }
        p.expect("return")?;
        p.expect("{")?;
        let mut fields = BTreeMap::new();
        while p.peek() != "}" {
            let field = p.name()?;
            let e = if p.peek() == ":" {
                p.take()?;
                p.expression(&[",", "}"])?
            } else {
                vec![field.clone()]
            };
            if fields.insert(field, e).is_some() {
                return Err(error("duplicate output field"));
            }
            if p.peek() != "," {
                break;
            }
            p.take()?;
        }
        p.expect("}")?;
        p.expect(";")?;
        p.expect("}")?;
        if fields.keys().cloned().collect::<BTreeSet<_>>()
            != record.fields.iter().map(|(n, _)| n.clone()).collect()
        {
            return Err(error(
                "return object must supply exactly the declared fields",
            ));
        }
        functions.push(Function {
            signature: Signature {
                name,
                params,
                returns,
            },
            requires,
            ensures,
            fields,
            bindings,
        });
    }
    if functions.is_empty() {
        return Err(error("at least one transition is required"));
    }
    drop(parse);
    let lower = crate::profile::span("web.records.lower");
    let mut lowered = String::new();
    let mut wrappers = String::new();
    let mut implementation_helpers = BTreeSet::new();
    for f in &functions {
        let s = &f.signature;
        let record = &records[&s.returns];
        let flat = flatten(&s.params, &records)?;
        let allowed = flat.iter().map(|(n, _)| n.clone()).collect::<BTreeSet<_>>();
        let params = flat
            .iter()
            .map(|(n, t)| format!("{n}: {t}"))
            .collect::<Vec<_>>()
            .join(", ");
        let args = flat
            .iter()
            .map(|(n, _)| n.clone())
            .collect::<Vec<_>>()
            .join(", ");
        let requires = f
            .requires
            .iter()
            .map(|e| expr(e, &allowed).map(|e| format!("requires({e});\n")))
            .collect::<Result<Vec<_>, _>>()?
            .join("");
        let mut bindings = BTreeMap::new();
        let mut local_helpers = Vec::new();
        for binding in &f.bindings {
            let value = bound_expr(&binding.initializer, &allowed, &bindings)?;
            let name = format!("g_{}__binding__{}", s.name, binding.name);
            let types = binding
                .annotation
                .as_deref()
                .map(|t| vec![t])
                .unwrap_or_else(|| vec!["boolean", "u64", "u8"]);
            let mut selected = None;
            for ty in types {
                let helper = format!(
                    "export function {name}({params}): {ty} {{ {requires} return {value}; }}\n"
                );
                // Infer types only. Every helper is subsequently proved, even
                // when its source binding is unused by any output expression.
                if web::parse(&(lowered.clone() + &helper)).is_ok() {
                    selected = Some(helper);
                    break;
                }
            }
            lowered.push_str(
                &selected.ok_or_else(|| {
                    error(format!("cannot type scalar binding `{}`", binding.name))
                })?,
            );
            bindings.insert(binding.name.clone(), format!("{name}({args})"));
            implementation_helpers.insert(name.clone());
            local_helpers.push(name);
        }
        let mut result_args = Vec::new();
        for (field, ty) in &record.fields {
            let name = format!("g_{}__{field}", s.name);
            lowered.push_str(&format!(
                "export function {name}({params}): {ty} {{ {requires} return {}; }}\n",
                bound_expr(&f.fields[field], &allowed, &bindings)?
            ));
            result_args.push(format!("{name}({args})"));
        }
        let result_params = record
            .fields
            .iter()
            .map(|(n, t)| format!("result__{n}: {t}"))
            .collect::<Vec<_>>()
            .join(", ");
        let mut post_allowed = allowed.clone();
        post_allowed.extend(record.fields.iter().map(|(n, _)| format!("result__{n}")));
        let post = if f.ensures.is_empty() {
            "true".into()
        } else {
            f.ensures
                .iter()
                .map(|e| expr(e, &post_allowed).map(|e| format!("({e})")))
                .collect::<Result<Vec<_>, _>>()?
                .join(" && ")
        };
        let sep = if params.is_empty() { "" } else { ", " };
        // The postcondition helper's own contract protects the relational formula.
        // The witness proves that every actual projection satisfies it together.
        lowered.push_str(&format!("export function g_{}__post({params}{sep}{result_params}): boolean {{ {requires} ensures(result === ({post})); return {post}; }}\n",s.name));
        lowered.push_str(&format!("export function g_{}__witness({params}): boolean {{ {requires} ensures(g_{}__post({args}{sep}{})); return true; }}\n",s.name,s.name,result_args.join(", ")));
        let js_params = s
            .params
            .iter()
            .map(|(n, _)| format!("v_{n}"))
            .collect::<Vec<_>>()
            .join(", ");
        wrappers.push_str(&format!("function w_{}({js_params}) {{\n", s.name));
        let mut js_args = Vec::new();
        for (name, ty) in &s.params {
            if primitive(ty) {
                js_args.push(format!("v_{name}"));
            } else {
                wrappers.push_str(&format!("  if (v_{name} === null || typeof v_{name} !== 'object') throw new TypeError('expected record: {name}');\n"));
                for (field, _) in &records[ty].fields {
                    // Snapshot once; getters cannot supply different values to
                    // separately verified projections of a single transition.
                    wrappers.push_str(&format!("  const v_{name}__{field} = v_{name}.{field};\n"));
                    js_args.push(format!("v_{name}__{field}"));
                }
            }
        }
        let js_args = js_args.join(", ");
        for helper in &local_helpers {
            // Preserve eager initialization; pure projections may recompute.
            wrappers.push_str(&format!("  f_{helper}({js_args});\n"));
        }
        for (field, _) in &record.fields {
            wrappers.push_str(&format!(
                "  const r_{field} = f_g_{}__{field}({js_args});\n",
                s.name
            ));
        }
        let out_args = record
            .fields
            .iter()
            .map(|(n, _)| format!("r_{n}"))
            .collect::<Vec<_>>()
            .join(", ");
        wrappers.push_str(&format!("  if (!f_g_{}__post({js_args}{sep}{out_args})) throw new Error('transition postcondition');\n",s.name));
        wrappers.push_str(&format!(
            "  return Object.freeze({{{}}});\n}}\nexport {{ w_{} as {} }};\n",
            record
                .fields
                .iter()
                .map(|(n, _)| format!("{n}: r_{n}"))
                .collect::<Vec<_>>()
                .join(", "),
            s.name,
            s.name
        ));
    }
    drop(lower);
    let program = web::parse(&lowered)?;
    let verification_contracts = serde_json::to_value(baseline::snapshot(&program)).unwrap();
    let mut public_contracts = baseline::snapshot(&program);
    public_contracts
        .functions
        .retain(|name, _| !implementation_helpers.contains(name));
    let protected = serde_json::json!({"schema_version":1,"semantics":"proof-web-record-v1","records":records,"signatures":functions.iter().map(|f|&f.signature).collect::<Vec<_>>(),"lowered":public_contracts});
    let javascript = web::emit(&program)?
        .lines()
        .filter(|line| !line.starts_with("export {"))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
        + &wrappers;
    Ok(web::Compiled {
        lowered: web::lower(&program),
        protected,
        verification_contracts,
        javascript,
    })
}
