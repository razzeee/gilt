//! Function-body change units. Artifacts carry inputs, never trusted proof assertions.
use crate::{
    Diagnostic, baseline, engine,
    symbolic::{ProofReport, Verifier},
    syntax::{self, Expr, Kind, Program},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
    path::Path,
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Chunk {
    pub schema_version: u32,
    pub semantics: String,
    pub base_sha256: String,
    pub baseline_sha256: String,
    pub candidate_sha256: String,
    pub function: String,
    pub before_body_sha256: String,
    pub after_body_sha256: String,
    pub candidate_source: String,
}

#[derive(Debug, Serialize)]
pub struct ChangeReport {
    pub schema_version: u32,
    pub status: &'static str,
    pub base_sha256: String,
    pub baseline_sha256: String,
    pub applied_functions: Vec<String>,
    pub impacted_functions: Vec<String>,
    pub diagnostics: Vec<Diagnostic>,
    pub proofs: Vec<ProofReport>,
    pub merged_sha256: Option<String>,
}

impl ChangeReport {
    fn new(base: &str, protected: &str) -> Self {
        Self {
            schema_version: 1,
            status: "passed",
            base_sha256: baseline::hash(base),
            baseline_sha256: baseline::hash(protected),
            applied_functions: Vec::new(),
            impacted_functions: Vec::new(),
            diagnostics: Vec::new(),
            proofs: Vec::new(),
            merged_sha256: None,
        }
    }
    fn fail(&mut self, diagnostic: Diagnostic) {
        self.status = "failed";
        self.diagnostics.push(diagnostic);
    }
    fn verify(&mut self, verifier: &mut Verifier, source: &str, protected: &str) -> bool {
        let proof = verifier.prove(source, Some(protected)).report;
        let passed = proof.status == "passed";
        if !passed {
            self.status = "failed";
        }
        self.proofs.push(proof);
        passed
    }
}

fn error(code: &str, message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(code, message, 0, 0)
}

fn parse(source: &str, protected: &str) -> Result<Program, Diagnostic> {
    let mut program = syntax::parse(source)?;
    engine::validate(&mut program)?;
    baseline::compare(&program, protected)?;
    Ok(program)
}

fn draft(base: &str, candidate: &str, protected: &str) -> Result<Chunk, Diagnostic> {
    let original = parse(base, protected)?;
    let changed = parse(candidate, protected)?;
    let tests = |p: &Program| {
        p.tests
            .iter()
            .map(|t| (t.name.clone(), t.body.to_string()))
            .collect::<Vec<_>>()
    };
    if tests(&original) != tests(&changed) {
        return Err(error(
            "chunk-test-change",
            "function-body chunks cannot change, remove, or reorder tests",
        ));
    }
    let changes = original
        .functions
        .iter()
        .filter_map(|before| {
            let after = changed
                .functions
                .iter()
                .find(|f| f.name == before.name)
                .unwrap();
            (before.body.to_string() != after.body.to_string()).then_some((before, after))
        })
        .collect::<Vec<_>>();
    if changes.len() != 1 {
        return Err(error(
            "chunk-scope",
            format!(
                "a chunk must change exactly one function body, found {}",
                changes.len()
            ),
        ));
    }
    let (before, after) = changes[0];
    Ok(Chunk {
        schema_version: 1,
        semantics: baseline::SEMANTICS.into(),
        base_sha256: baseline::hash(base),
        baseline_sha256: baseline::hash(protected),
        candidate_sha256: baseline::hash(candidate),
        function: before.name.clone(),
        before_body_sha256: baseline::hash(before.body.to_string()),
        after_body_sha256: baseline::hash(after.body.to_string()),
        candidate_source: candidate.into(),
    })
}

fn calls(expr: &Expr, result: &mut BTreeSet<String>) {
    match &expr.kind {
        Kind::Call(name, args) => {
            result.insert(name.clone());
            for arg in args {
                calls(arg, result);
            }
        }
        Kind::Binary(_, a, b) => {
            calls(a, result);
            calls(b, result);
        }
        Kind::If(c, a, b) => {
            calls(c, result);
            calls(a, result);
            calls(b, result);
        }
        Kind::Not(e) => calls(e, result),
        _ => (),
    }
}

pub fn impacted(program: &Program, changed: &[String]) -> Vec<String> {
    let mut result: BTreeSet<String> = changed.iter().cloned().collect();
    loop {
        let before = result.len();
        for function in &program.functions {
            let mut dependencies = BTreeSet::new();
            calls(&function.body, &mut dependencies);
            for expr in function.requires.iter().chain(&function.ensures) {
                calls(expr, &mut dependencies);
            }
            if !dependencies.is_disjoint(&result) {
                result.insert(function.name.clone());
            }
        }
        if before == result.len() {
            return result.into_iter().collect();
        }
    }
}

pub fn create(
    base: &str,
    candidate: &str,
    protected: &str,
    verifier: &mut Verifier,
) -> (ChangeReport, Option<Chunk>) {
    let mut report = ChangeReport::new(base, protected);
    let chunk = match draft(base, candidate, protected) {
        Ok(c) => c,
        Err(e) => {
            report.fail(e);
            return (report, None);
        }
    };
    report.applied_functions.push(chunk.function.clone());
    report.impacted_functions = impacted(&syntax::parse(base).unwrap(), &report.applied_functions);
    if !report.verify(verifier, base, protected) || !report.verify(verifier, candidate, protected) {
        return (report, None);
    }
    (report, Some(chunk))
}

pub fn merge(
    base: &str,
    chunks: &[Chunk],
    protected: &str,
    verifier: &mut Verifier,
) -> (ChangeReport, Option<String>) {
    let mut report = ChangeReport::new(base, protected);
    let original = match parse(base, protected) {
        Ok(p) => p,
        Err(e) => {
            report.fail(e);
            return (report, None);
        }
    };
    if chunks.is_empty() {
        report.fail(error("chunk-empty", "merge requires at least one chunk"));
        return (report, None);
    }
    let mut replacements: BTreeMap<String, (usize, usize, String)> = BTreeMap::new();
    for chunk in chunks {
        if chunk.base_sha256 != report.base_sha256
            || chunk.baseline_sha256 != report.baseline_sha256
        {
            report.fail(error(
                "chunk-stale",
                "chunk base or baseline differs from the exact merge inputs",
            ));
            return (report, None);
        }
        let expected = match draft(base, &chunk.candidate_source, protected) {
            Ok(c) => c,
            Err(e) => {
                report.fail(e);
                return (report, None);
            }
        };
        if *chunk != expected {
            report.fail(error(
                "chunk-integrity",
                "chunk metadata does not match its source inputs",
            ));
            return (report, None);
        }
        let candidate = syntax::parse(&chunk.candidate_source).unwrap();
        let after = candidate
            .functions
            .iter()
            .find(|f| f.name == chunk.function)
            .unwrap();
        let before = original
            .functions
            .iter()
            .find(|f| f.name == chunk.function)
            .unwrap();
        let replacement = after.body.to_string();
        if let Some((_, _, existing)) = replacements.get(&chunk.function) {
            if *existing != replacement {
                report.fail(error(
                    "chunk-conflict",
                    format!(
                        "different edits to function `{}` cannot be combined automatically",
                        chunk.function
                    ),
                ));
                return (report, None);
            }
        } else {
            replacements.insert(
                chunk.function.clone(),
                (before.body.start, before.body.end, replacement),
            );
        }
    }
    report.applied_functions = replacements.keys().cloned().collect();
    report.impacted_functions = impacted(&original, &report.applied_functions);
    if !report.verify(verifier, base, protected) {
        return (report, None);
    }
    // Re-establish each candidate in this process; serialized artifacts confer no trust.
    for chunk in chunks {
        if !report.verify(verifier, &chunk.candidate_source, protected) {
            return (report, None);
        }
    }
    let mut spans = replacements.into_values().collect::<Vec<_>>();
    spans.sort_by_key(|(start, _, _)| std::cmp::Reverse(*start));
    let mut source = base.to_string();
    for (start, end, replacement) in spans {
        source.replace_range(start..end, &replacement);
    }
    if !report.verify(verifier, &source, protected) {
        return (report, None);
    }
    report.merged_sha256 = Some(baseline::hash(&source));
    (report, Some(source))
}

/// Publish a complete output atomically without overwriting any existing path.
pub fn publish(path: &Path, content: &[u8]) -> std::io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(content)?;
    file.as_file().sync_all()?;
    file.persist_noclobber(path).map_err(|e| e.error)?;
    Ok(())
}
