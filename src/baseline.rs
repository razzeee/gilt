use crate::{Diagnostic, engine, syntax::Program};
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
    pub requires: Vec<String>,
    pub ensures: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decreases: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Baseline {
    pub schema_version: u32,
    pub semantics: String,
    pub functions: BTreeMap<String, Contract>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definitions: Option<BTreeMap<String, String>>,
}

pub fn snapshot(program: &Program) -> Baseline {
    Baseline {
        schema_version: 1,
        definitions: None,
        semantics: SEMANTICS.into(),
        functions: program
            .functions
            .iter()
            .map(|f| {
                (
                    f.name.clone(),
                    Contract {
                        parameters: f
                            .params
                            .iter()
                            .map(|(n, t)| (n.clone(), t.to_string()))
                            .collect(),
                        returns: f.returns.to_string(),
                        requires: f.requires.iter().map(ToString::to_string).collect(),
                        ensures: f.ensures.iter().map(ToString::to_string).collect(),
                        decreases: f.decreases.clone(),
                    },
                )
            })
            .collect(),
    }
}

pub fn pinned_snapshot(program: &Program) -> Result<Baseline, Diagnostic> {
    let mut baseline = snapshot(program);
    baseline.schema_version = 2;
    baseline.definitions = Some(definitions(program, None)?);
    Ok(baseline)
}

fn definitions(
    program: &Program,
    reviewed: Option<&BTreeMap<String, String>>,
) -> Result<BTreeMap<String, String>, Diagnostic> {
    let mut program = program.clone();
    engine::validate(&mut program)?;
    let functions: BTreeMap<_, _> = program
        .functions
        .iter()
        .map(|f| (f.name.as_str(), f))
        .collect();
    let mut pending = Vec::new();
    for f in &program.functions {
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
        let body = function.body.to_string();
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
    program.require_builtin_types("contract comparison")?;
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
    let current = snapshot(program);
    let pinned = baseline
        .definitions
        .as_ref()
        .map(|expected| definitions(program, Some(expected)))
        .transpose()?;
    for (name, contract) in &baseline.functions {
        if current.functions.get(name) != Some(contract) {
            let span = program
                .functions
                .iter()
                .find(|f| f.name == *name)
                .map(|f| {
                    f.requires
                        .iter()
                        .zip(&contract.requires)
                        .chain(f.ensures.iter().zip(&contract.ensures))
                        .find(|(expr, expected)| expr.to_string() != **expected)
                        .map_or(f.name_start..f.header_end, |(expr, _)| expr.start..expr.end)
                })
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
    for name in current.functions.keys() {
        if !baseline.functions.contains_key(name) {
            return Err(Diagnostic::new(
                "contract-added",
                format!("new contract `{name}` needs an explicitly reviewed baseline update"),
                0,
                0,
            ));
        }
    }
    if pinned != baseline.definitions {
        return Err(Diagnostic::new(
            "dependency-changed",
            "reviewed contract dependency disappeared",
            0,
            0,
        ));
    }
    Ok(())
}
