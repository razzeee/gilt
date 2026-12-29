pub mod audit;
pub mod baseline;
mod cache_store;
pub mod chunks;
pub mod comments;
pub mod engine;
pub mod ir;
pub mod llvm;
pub mod lsp;
pub mod manifest;
pub mod native;
pub mod preview;
pub mod profile;
pub mod runtime;
pub mod storage;
pub mod symbolic;
pub mod syntax;
pub mod web;
mod web_records;
pub mod workflow;
pub mod workspace_manifest;

use serde::Serialize;
use std::collections::BTreeMap;

pub struct InvalidSource {
    pub prefix: String,
    pub diagnostic: Diagnostic,
    pub sha256: String,
}

pub fn validate_source_path(path: &std::path::Path) -> Result<(), String> {
    if path.extension().is_some_and(|ext| ext == "proof") {
        return Err(format!(
            "unsupported source path {}; rename it to {}",
            path.display(),
            path.with_extension("gilt").display()
        ));
    }
    Ok(())
}

impl InvalidSource {
    pub fn path_error(path: &std::path::Path) -> Option<Box<Self>> {
        validate_source_path(path).err().map(|message| {
            Box::new(Self {
                prefix: String::new(),
                diagnostic: Diagnostic::new("source-path", message, 0, 0),
                sha256: String::new(),
            })
        })
    }
}

pub fn read_source(path: &std::path::Path) -> std::io::Result<Result<String, Box<InvalidSource>>> {
    if let Some(error) = InvalidSource::path_error(path) {
        return Ok(Err(error));
    }
    Ok(decode_source(std::fs::read(path)?))
}

pub fn decode_source(bytes: Vec<u8>) -> Result<String, Box<InvalidSource>> {
    String::from_utf8(bytes).map_err(|error| {
        let utf8 = error.utf8_error();
        let start = utf8.valid_up_to();
        let end = utf8
            .error_len()
            .map_or(error.as_bytes().len(), |len| start + len);
        let mut bytes = error.into_bytes();
        let sha256 = baseline::hash(&bytes);
        bytes.truncate(start);
        Box::new(InvalidSource {
            prefix: String::from_utf8(bytes).unwrap(),
            diagnostic: Diagnostic::new("syntax", "invalid UTF-8 in source", start, end),
            sha256,
        })
    })
}

pub fn compiler_sha256() -> std::io::Result<&'static str> {
    use sha2::{Digest, Sha256};
    use std::{fs::File, io, sync::OnceLock};
    static DIGEST: OnceLock<String> = OnceLock::new();
    if let Some(value) = DIGEST.get() {
        return Ok(value);
    }
    #[cfg(target_os = "linux")]
    let mut file = File::open("/proc/self/exe")?;
    #[cfg(not(target_os = "linux"))]
    let mut file = File::open(std::env::current_exe()?)?;
    let mut hash = Sha256::new();
    io::copy(&mut file, &mut hash)?;
    Ok(DIGEST.get_or_init(|| format!("{:x}", hash.finalize())))
}

#[derive(Clone, Debug, Serialize)]
pub struct Diagnostic {
    pub code: String,
    pub message: String,
    /// UTF-8 byte offsets into the source file, end exclusive.
    pub start: usize,
    pub end: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counterexample: Option<BTreeMap<String, engine::Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<Box<Branch>>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Branch {
    pub guard: std::ops::Range<usize>,
    pub condition: bool,
    pub selected: std::ops::Range<usize>,
    pub result: engine::Value,
}

impl Diagnostic {
    pub fn location(&self, source: &str) -> String {
        let text = source.get(self.start..self.end).unwrap_or_default();
        format!("bytes {}..{} `{text}`", self.start, self.end)
    }

    pub fn help(&self) -> Option<&'static str> {
        match self.code.as_str() {
            "arithmetic" | "spec-arithmetic" => {
                Some("Check the boundary case before evaluating this expression.")
            }
            "postcondition" => Some(
                "Trace the returned value for this input and compare it with the `ensures` expression.",
            ),
            "precondition" => Some(
                "Check that the arguments satisfy the called function's `requires` clauses on this path.",
            ),
            "vacuous-contract" => Some(
                "Find one input that satisfies every `requires` clause. Check for contradictory bounds.",
            ),
            "name" => Some(
                "Check the spelling against the parameters and function declarations in this file.",
            ),
            _ => None,
        }
    }

    pub fn new(code: &str, message: impl Into<String>, start: usize, end: usize) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            start,
            end,
            counterexample: None,
            branch: None,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub schema_version: u32,
    pub evidence_kind: &'static str,
    pub status: &'static str,
    pub diagnostics: Vec<Diagnostic>,
    pub functions: Vec<engine::FunctionResult>,
    pub tests_passed: usize,
}

impl Default for Report {
    fn default() -> Self {
        Self {
            schema_version: 1,
            evidence_kind: "exhaustive-verification",
            status: "passed",
            diagnostics: Vec::new(),
            functions: Vec::new(),
            tests_passed: 0,
        }
    }
}

impl Report {
    pub fn fail(&mut self, diagnostic: Diagnostic) {
        self.status = "failed";
        self.diagnostics.push(diagnostic);
    }
}

pub fn check(source: &str, run_tests: bool) -> Report {
    let mut report = Report::default();
    let mut program = match syntax::parse(source) {
        Ok(p) => p,
        Err(e) => {
            report.fail(e);
            return report;
        }
    };
    if let Err(e) = engine::typecheck(&mut program) {
        report.fail(e);
        return report;
    }
    engine::verify(&program, &mut report);
    if run_tests {
        engine::run_tests(&program, &mut report);
    }
    report
}

/// Execute named examples only. A passing result makes no universal proof claim.
pub fn examples(source: &str) -> Report {
    let mut report = Report {
        evidence_kind: "examples-only",
        ..Report::default()
    };
    match syntax::parse(source).and_then(|mut program| {
        engine::typecheck(&mut program)?;
        Ok(program)
    }) {
        Ok(program) => engine::run_tests(&program, &mut report),
        Err(diagnostic) => report.fail(diagnostic),
    }
    report
}
