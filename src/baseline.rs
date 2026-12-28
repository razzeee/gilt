use crate::{Diagnostic, syntax::Program};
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
}

pub fn snapshot(program: &Program) -> Baseline {
    Baseline {
        schema_version: 1,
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

pub fn compare(program: &Program, text: &str) -> Result<(), Diagnostic> {
    program.require_builtin_types("contract comparison")?;
    let baseline: Baseline = serde_json::from_str(text)
        .map_err(|e| Diagnostic::new("baseline-invalid", e.to_string(), 0, 0))?;
    if baseline.schema_version != 1 || baseline.semantics != SEMANTICS {
        return Err(Diagnostic::new(
            "baseline-version",
            "baseline schema or semantics version does not match",
            0,
            0,
        ));
    }
    let current = snapshot(program);
    for (name, contract) in &baseline.functions {
        if current.functions.get(name) != Some(contract) {
            return Err(Diagnostic::new(
                "contract-changed",
                format!(
                    "protected signature or contract for `{name}` changed or disappeared; implementation changes cannot authorize specification changes"
                ),
                0,
                0,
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
    Ok(())
}
