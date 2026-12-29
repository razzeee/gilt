use crate::{
    Diagnostic, engine,
    syntax::{Function, Kind, Program, Type},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub const SEMANTICS: &str = "proof-pure-unsigned-v2";

pub fn hash(bytes: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(bytes.as_ref()))
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Contract {
    pub parameters: Vec<(String, String)>,
    pub returns: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    layouts: BTreeMap<String, Layout>,
    pub requires: Vec<String>,
    pub ensures: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decreases: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Layout {
    Record(Vec<String>),
    Enum(Vec<String>),
}

fn ambiguous_type<'a>(
    layouts: &'a BTreeMap<String, Layout>,
    roots: impl Iterator<Item = &'a str>,
) -> Option<&'a str> {
    if !layouts.contains_key("u16") && !layouts.contains_key("u32") {
        return None;
    }
    let builtin = |name: &str| name.starts_with("Option<") || name.starts_with("Result<");
    let members = layouts
        .iter()
        .filter(|(name, _)| !builtin(name))
        .flat_map(|(_, layout)| {
            let entries = match layout {
                Layout::Record(entries) | Layout::Enum(entries) => entries,
            };
            entries.iter().filter_map(|entry| match layout {
                Layout::Record(_) => Some(entry.split_once(": ")?.1),
                Layout::Enum(_) => entry.split_once('(')?.1.strip_suffix(')'),
            })
        });
    let mut seen = std::collections::BTreeSet::new();
    for name in layouts.keys() {
        let Some((_, args)) = name.split_once('<') else {
            continue;
        };
        let mut depth = 0;
        let mut start = 0;
        for (i, ch) in args.char_indices() {
            match ch {
                ',' | '>' if depth == 0 => {
                    seen.insert(args[start..i].trim());
                    start = i + 1;
                }
                '<' => depth += 1,
                '>' => depth -= 1,
                _ => {}
            }
        }
    }
    roots.chain(members).find(|ty| {
        layouts.contains_key(*ty)
            && (matches!(*ty, "u16" | "u32")
                || builtin(ty)
                    && ty
                        .split(['<', '>', ',', ' '])
                        .skip(1)
                        .all(|arg| matches!(arg, "" | "u8" | "u16" | "u32" | "u64" | "bool")))
            && !seen.insert(*ty)
    })
}

fn reviewed_name<T>(program: &Program, ty: Type, layouts: &BTreeMap<String, T>) -> String {
    let name = program.type_name(ty);
    if matches!(ty, Type::Record(_) | Type::Enum(_)) || !layouts.contains_key(&name) {
        return name;
    }
    ty.name_with(&program.records, &program.enums, |s| {
        layouts.contains_key(s)
    })
}

fn layouts(program: &Program, types: impl Iterator<Item = Type>) -> BTreeMap<String, Layout> {
    let mut reachable = BTreeMap::new();
    let mut pending: Vec<_> = types.collect();
    while let Some(ty) = pending.pop() {
        if !matches!(ty, Type::Record(_) | Type::Enum(_)) {
            continue;
        }
        let name = program.type_name(ty);
        if reachable.insert(name.clone(), ty).is_some() {
            continue;
        }
        if let Some(arguments) = program.type_arguments.get(&name) {
            pending.extend(arguments);
        }
        match ty {
            Type::Record(id) => pending.extend(program.records[id].fields.iter().map(|f| f.value)),
            Type::Enum(id) => {
                pending.extend(program.enums[id].variants.iter().filter_map(|v| v.payload))
            }
            _ => unreachable!(),
        }
    }
    let mut result = BTreeMap::new();
    for (name, &ty) in &reachable {
        let type_name = |t| reviewed_name(program, t, &reachable);
        let layout = match ty {
            Type::Record(id) => Layout::Record(
                program.records[id]
                    .fields
                    .iter()
                    .map(|f| format!("{}: {}", f.name, type_name(f.value)))
                    .collect(),
            ),
            Type::Enum(id) => Layout::Enum(
                program.enums[id]
                    .variants
                    .iter()
                    .map(|case| match case.payload {
                        Some(t) => format!("{}({})", case.name, type_name(t)),
                        None => case.name.clone(),
                    })
                    .collect(),
            ),
            _ => unreachable!(),
        };
        result.insert(name.clone(), layout);
    }
    result
}

fn callers(program: &Program, function: &str) -> String {
    let mut detail = String::new();
    for f in &program.functions {
        let mut calls = false;
        for expr in f.requires.iter().chain(&f.ensures).chain([&f.body]) {
            engine::visit_calls(expr, &mut |name, _| calls |= name == function);
        }
        if calls {
            detail.push_str(&format!("; caller: `{}`", f.name));
        }
    }
    detail
}

impl Contract {
    pub fn change_span(&self, function: &Function) -> std::ops::Range<usize> {
        for (clauses, expected) in [
            (&function.requires, &self.requires),
            (&function.ensures, &self.ensures),
        ] {
            for (index, clause) in clauses.iter().enumerate() {
                let prior = expected.get(index);
                if prior != Some(&clause.reviewed(prior)) {
                    return clause.start..clause.end;
                }
            }
        }
        function.name_start..function.header_end
    }

    pub fn layout_change(
        &self,
        candidate: &Self,
        program: &Program,
        function: &str,
    ) -> Option<Diagnostic> {
        if self.layouts == candidate.layouts {
            return None;
        }
        for (name, before) in &self.layouts {
            let Some(after) = candidate.layouts.get(name) else {
                continue;
            };
            if before == after {
                continue;
            }
            let (a, b) = match (before, after) {
                (Layout::Record(a), Layout::Record(b)) | (Layout::Enum(a), Layout::Enum(b)) => {
                    (a, b)
                }
                _ => continue,
            };
            let i = a.iter().zip(b).take_while(|(a, b)| a == b).count();
            let (position, start, end) = match after {
                Layout::Record(_) => {
                    let record = program.records.iter().find(|r| r.name == *name)?;
                    let field = record.fields.get(i);
                    let start = field.map_or(record.start, |f| f.start);
                    let len = field
                        .map_or_else(|| name.find('<').unwrap_or(name.len()), |f| f.name.len());
                    (format!("field {}", i + 1), start, start + len)
                }
                Layout::Enum(_) => {
                    let decl = program.enums.iter().find(|d| d.name == *name)?;
                    (format!("tag {i}"), decl.start, decl.end)
                }
            };
            let expected = a.get(i).map_or("<absent>", String::as_str);
            let found = b.get(i).map_or("<absent>", String::as_str);
            return Some(Diagnostic::new(
                "contract-changed",
                format!(
                    "layout of `{name}` in `{function}` changed at {position}: expected `{expected}`, found `{found}`{}",
                    callers(program, function)
                ),
                start,
                end,
            ));
        }
        let declaration = program.functions.iter().find(|f| f.name == function)?;
        let detail = if self.returns != candidate.returns {
            format!(
                "result type changed from `{}` to `{}`",
                self.returns, candidate.returns
            )
        } else if let Some(((param, old), (_, new))) = self
            .parameters
            .iter()
            .zip(&candidate.parameters)
            .find(|(a, b)| a.1 != b.1)
        {
            format!("parameter `{param}` changed from `{old}` to `{new}`")
        } else {
            "public type layout changed".into()
        };
        Some(Diagnostic::new(
            "contract-changed",
            format!(
                "signature of `{function}`: {detail}{}",
                callers(program, function)
            ),
            declaration.name_start,
            declaration.header_end,
        ))
    }
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Baseline {
    pub schema_version: u32,
    pub semantics: String,
    pub functions: BTreeMap<String, Contract>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    distinct_integer_types: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definitions: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bindings: Option<BTreeMap<String, Bindings>>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Bindings {
    targets: Vec<(String, String)>,
    layouts: BTreeMap<String, Layout>,
}

impl Baseline {
    fn ambiguous_reference(&self) -> Option<(&str, &str)> {
        for (name, contract) in &self.functions {
            let types = contract
                .parameters
                .iter()
                .map(|(_, ty)| ty.as_str())
                .chain([contract.returns.as_str()]);
            if let Some(ty) = ambiguous_type(&contract.layouts, types) {
                return Some((name, ty));
            }
        }
        self.bindings.as_ref()?.iter().find_map(|(name, binding)| {
            let types = binding.targets.iter().map(|(_, ty)| ty.as_str());
            ambiguous_type(&binding.layouts, types).map(|ty| (name.as_str(), ty))
        })
    }

    pub fn same_bindings(&self, other: &Self, name: &str) -> bool {
        self.bindings.as_ref().and_then(|b| b.get(name))
            == other.bindings.as_ref().and_then(|b| b.get(name))
    }

    pub fn layout_change(&self, candidate: &Self, program: &Program) -> Option<Diagnostic> {
        let (name, before, after) = self
            .functions
            .iter()
            .filter_map(|(name, before)| {
                let after = candidate.functions.get(name)?;
                (before.layouts != after.layouts).then_some((name, before, after))
            })
            .min_by_key(|(_, before, after)| {
                before.returns == after.returns
                    && before.layouts.get(&before.returns) == after.layouts.get(&after.returns)
            })?;
        before.layout_change(after, program, name)
    }
}

pub fn snapshot(program: &Program) -> Baseline {
    snapshot_for_review(program, None)
}

fn snapshot_for_review(program: &Program, prior: Option<&Baseline>) -> Baseline {
    let mut typed;
    let program = if !program.enums.is_empty()
        && program
            .functions
            .iter()
            .any(|f| f.requires.iter().chain(&f.ensures).any(|e| e.ty.is_none()))
    {
        typed = program.clone();
        if engine::typecheck(&mut typed).is_ok() {
            &typed
        } else {
            program
        }
    } else {
        program
    };
    let mut baseline = Baseline {
        distinct_integer_types: false,
        schema_version: 1,
        definitions: None,
        bindings: None,
        semantics: SEMANTICS.into(),
        functions: program
            .functions
            .iter()
            .map(|f| {
                let expected = prior.and_then(|b| b.functions.get(&f.name));
                let layouts = layouts(program, f.params.iter().map(|p| p.1).chain([f.returns]));
                (
                    f.name.clone(),
                    Contract {
                        parameters: f
                            .params
                            .iter()
                            .map(|(n, t)| (n.clone(), reviewed_name(program, *t, &layouts)))
                            .collect(),
                        returns: reviewed_name(program, f.returns, &layouts),
                        layouts,
                        requires: f
                            .requires
                            .iter()
                            .enumerate()
                            .map(|(i, e)| e.reviewed(expected.and_then(|c| c.requires.get(i))))
                            .collect(),
                        ensures: f
                            .ensures
                            .iter()
                            .enumerate()
                            .map(|(i, e)| e.reviewed(expected.and_then(|c| c.ensures.get(i))))
                            .collect(),
                        decreases: f.decreases.clone(),
                    },
                )
            })
            .collect(),
    };
    baseline.distinct_integer_types = baseline.ambiguous_reference().is_some();
    baseline
}

pub fn pinned_snapshot(program: &Program) -> Result<Baseline, Diagnostic> {
    pin(program, None, &[])
}

pub fn protected_snapshot(program: &Program) -> Result<Baseline, Diagnostic> {
    let roots: &[&str] = if program.functions.iter().any(|f| f.name == "invariant") {
        &["initial", "invariant", "admitted"]
    } else {
        &[]
    };
    pin(program, None, roots)
}

fn pin(
    program: &Program,
    reviewed: Option<&BTreeMap<String, String>>,
    roots: &[&str],
) -> Result<Baseline, Diagnostic> {
    let mut program = program.clone();
    engine::typecheck(&mut program)?;
    let mut baseline = snapshot(&program);
    baseline.schema_version = 2;
    let bodies = definitions(&program, reviewed, roots)?;
    let mut bindings = BTreeMap::new();
    for f in &program.functions {
        let body = bodies.contains_key(&f.name).then_some(&f.body);
        let mut types = Vec::new();
        let mut targets = Vec::new();
        for expr in f.requires.iter().chain(&f.ensures).chain(body) {
            engine::visit_expr(expr, &mut |node| {
                types.extend(node.ty);
                let target = match &node.kind {
                    Kind::Call(name, _) => format!("function:{name}"),
                    Kind::Construct(case, _) => format!("constructor:{}", case.tag()),
                    _ => return,
                };
                targets.push((target, node.ty));
            });
        }
        let layouts = layouts(&program, types.into_iter());
        let targets = targets
            .into_iter()
            .map(|(target, ty)| {
                (
                    target,
                    ty.map(|t| reviewed_name(&program, t, &layouts))
                        .unwrap_or_default(),
                )
            })
            .collect();
        bindings.insert(f.name.clone(), Bindings { targets, layouts });
    }
    baseline.bindings = Some(bindings);
    baseline.distinct_integer_types = baseline.ambiguous_reference().is_some();
    baseline.definitions = Some(bodies);
    Ok(baseline)
}

fn definitions(
    program: &Program,
    reviewed: Option<&BTreeMap<String, String>>,
    roots: &[&str],
) -> Result<BTreeMap<String, String>, Diagnostic> {
    program.require_non_generic_functions("contract dependencies")?;
    let functions: BTreeMap<_, _> = program
        .functions
        .iter()
        .map(|f| (f.name.as_str(), f))
        .collect();
    let mut pending = Vec::new();
    for f in &program.functions {
        if roots.contains(&f.name.as_str()) {
            pending.push((f.name.as_str(), &f.body));
        }
        for expr in f.requires.iter().chain(&f.ensures) {
            engine::visit_calls(expr, &mut |name, site| pending.push((name, site)));
        }
    }
    let mut bodies = BTreeMap::new();
    while let Some((name, site)) = pending.pop() {
        if bodies.contains_key(name) {
            continue;
        }
        let function = functions[name];
        if let Some(tail) = engine::tail(function) {
            return Err(Diagnostic::new(
                "dependency-cycle",
                format!("reviewed contract dependency `{name}` calls itself"),
                tail.call.start,
                tail.call.end,
            ));
        }
        let body = function.body.reviewed(reviewed.and_then(|b| b.get(name)));
        if reviewed.is_some_and(|expected| expected.get(name) != Some(&body)) {
            return Err(Diagnostic::new(
                "dependency-changed",
                format!(
                    "definition of `{name}` used by a reviewed contract changed; review its definition before accepting this edit"
                ),
                site.start,
                site.end,
            ));
        }
        bodies.insert(name.to_owned(), body);
        engine::visit_calls(&function.body, &mut |name, site| pending.push((name, site)));
    }
    Ok(bodies)
}

pub fn compare(program: &Program, text: &str) -> Result<(), Diagnostic> {
    program.require_non_generic_functions("contract comparison")?;
    let baseline: Baseline = serde_json::from_str(text)
        .map_err(|e| Diagnostic::new("baseline-invalid", e.to_string(), 0, 0))?;
    if !matches!(
        (baseline.schema_version, &baseline.definitions),
        (1, None) | (2, Some(_))
    ) || baseline.semantics != SEMANTICS
    {
        return Err(Diagnostic::new(
            "baseline-version",
            "baseline schema or semantics version does not match",
            0,
            0,
        ));
    }
    if !baseline.distinct_integer_types
        && let Some((name, ty)) = baseline.ambiguous_reference()
    {
        let span = program
            .functions
            .iter()
            .find(|f| f.name == name)
            .map(|f| f.name_start..f.header_end)
            .unwrap_or_default();
        return Err(Diagnostic::new(
            "review-required",
            format!(
                "ambiguous type `{ty}` in the baseline for `{name}`; review the original source to distinguish integers from named types before approving a new snapshot"
            ),
            span.start,
            span.end,
        ));
    }
    let current = snapshot_for_review(program, Some(&baseline));
    let pinned = baseline
        .definitions
        .as_ref()
        .map(|expected| pin(program, Some(expected), &[]))
        .transpose()?;
    if let Some(error) = baseline.layout_change(&current, program) {
        return Err(error);
    }
    for (name, contract) in &baseline.functions {
        if current.functions.get(name) != Some(contract) {
            let span = program
                .functions
                .iter()
                .find(|f| f.name == *name)
                .map(|f| contract.change_span(f))
                .unwrap_or_default();
            return Err(Diagnostic::new(
                "contract-changed",
                format!(
                    "protected signature or contract for `{name}` changed or disappeared; implementation changes cannot authorize specification changes"
                ),
                span.start,
                span.end,
            ));
        }
    }
    for f in &program.functions {
        let name = &f.name;
        if !baseline.functions.contains_key(name) {
            return Err(Diagnostic::new(
                "contract-added",
                format!("new contract `{name}` needs an explicitly reviewed baseline update"),
                f.name_start,
                f.header_end,
            ));
        }
    }
    if let Some(pinned) = pinned.as_ref()
        && baseline.bindings.is_some()
        && let Some(f) = program
            .functions
            .iter()
            .find(|f| !baseline.same_bindings(pinned, &f.name))
    {
        return Err(Diagnostic::new(
            "dependency-changed",
            format!("resolved calls or types in `{}` changed", f.name),
            f.span.start,
            f.span.end,
        ));
    }
    if pinned.and_then(|b| b.definitions) != baseline.definitions {
        return Err(Diagnostic::new(
            "dependency-changed",
            "reviewed contract dependency disappeared",
            0,
            0,
        ));
    }
    Ok(())
}
