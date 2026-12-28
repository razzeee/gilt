use serde::Deserialize;
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Lint {
    pub deny_comments: bool,
    pub deny_implementation_comments: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Verify {
    pub contracts: PathBuf,
    pub proof: String,
    #[serde(default)]
    pub deny_warnings: bool,
    #[serde(default)]
    pub examples: Option<BTreeMap<String, PathBuf>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub edition: u8,
    pub sources: Vec<PathBuf>,
    #[serde(default)]
    pub benchmarks: Vec<PathBuf>,
    #[serde(default)]
    pub lint: Lint,
    pub verify: Verify,
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let m: Self = serde_json::from_str(text)?;
        if m.edition != 1 || m.verify.proof != "required" || m.sources.is_empty() {
            return Err("expected edition 1, nonempty sources and required proof".into());
        }
        Ok(m)
    }
}
