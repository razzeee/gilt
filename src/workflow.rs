//! Deterministic feedback-workload benchmark, not a measurement of human/agent productivity.
use crate::{
    Report, baseline, engine,
    symbolic::{self, Verifier},
    syntax,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    time::Instant,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    id: String,
    prompt: String,
    body_edits: BTreeMap<String, String>,
    expected_valid: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Workload {
    schema_version: u32,
    base: String,
    baseline: String,
    cases: Vec<Case>,
}

pub fn benchmark(path: &Path, rounds: usize, solver: &str) -> Result<Value, String> {
    checked_benchmark(path, rounds, solver)?.map_err(|error| error.diagnostic.message)
}

pub fn checked_benchmark(
    path: &Path,
    rounds: usize,
    solver: &str,
) -> Result<Result<Value, Box<crate::InvalidSource>>, String> {
    if !(1..=30).contains(&rounds) {
        return Err("rounds must be in 1..=30".into());
    }
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let workload: Workload = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if let Some(error) = crate::InvalidSource::path_error(Path::new(&workload.base)) {
        return Ok(Err(error));
    }
    if workload.schema_version != 1 || workload.cases.is_empty() {
        return Err("unsupported or empty workload".into());
    }
    let root = path.parent().unwrap_or_else(|| Path::new("."));
    let base = fs::read_to_string(root.join(&workload.base)).map_err(|e| e.to_string())?;
    let protected = fs::read_to_string(root.join(&workload.baseline)).map_err(|e| e.to_string())?;
    let mut program = syntax::parse(&base).map_err(|e| e.message)?;
    engine::validate(&mut program).map_err(|e| e.message)?;
    baseline::compare(&program, &protected).map_err(|e| e.message)?;
    let mut names = BTreeSet::new();
    let mut sources = Vec::new();
    for case in &workload.cases {
        if !names.insert(&case.id) {
            return Err("duplicate workload case".into());
        }
        let mut edits = Vec::new();
        for (name, body) in &case.body_edits {
            let function = program
                .functions
                .iter()
                .find(|f| f.name == *name)
                .ok_or_else(|| format!("unknown edit target `{name}`"))?;
            if function.derived_body() {
                return Err(format!("add an explicit body before editing `{name}`"));
            }
            edits.push((function.body.start, function.body.end, body));
        }
        edits.sort_by_key(|(start, _, _)| std::cmp::Reverse(*start));
        let mut source = base.clone();
        for (start, end, body) in edits {
            source.replace_range(start..end, body);
        }
        sources.push(source);
    }
    let methods = ["tests-and-baseline", "cold-proof", "session-proof"];
    let mut measurements = Vec::new();
    let mut solver_version = String::new();
    for round in 0..rounds {
        // Rotate method order to reduce systematic warm-up/order bias.
        for offset in 0..methods.len() {
            let method = methods[(round + offset) % methods.len()];
            let mut session = Verifier::new(solver);
            for (case, source) in workload.cases.iter().zip(&sources) {
                let start = Instant::now();
                let (accepted, queries, hits, codes) = if method == "tests-and-baseline" {
                    let mut report = Report::default();
                    match syntax::parse(source).and_then(|mut p| {
                        engine::validate(&mut p)?;
                        baseline::compare(&p, &protected)?;
                        Ok(p)
                    }) {
                        Ok(p) => engine::run_tests(&p, &mut report),
                        Err(e) => report.fail(e),
                    }
                    (
                        report.status == "passed",
                        0,
                        0,
                        report
                            .diagnostics
                            .iter()
                            .map(|d| d.code.clone())
                            .collect::<Vec<_>>(),
                    )
                } else {
                    let report = if method == "session-proof" {
                        session.prove(source, Some(&protected))
                    } else {
                        symbolic::prove(source, Some(&protected), solver)
                    }
                    .report;
                    if report.solver.is_empty()
                        || report.functions.iter().any(|f| f.status == "inconclusive")
                        || report.diagnostics.iter().any(|d| d.code == "solver")
                    {
                        return Err(format!(
                            "benchmark infrastructure/inconclusive failure for {}: {:?}",
                            case.id, report.diagnostics
                        ));
                    }
                    solver_version = report.solver.clone();
                    (
                        report.status == "passed",
                        report.solver_queries,
                        report.cache_hits,
                        report.diagnostics.iter().map(|d| d.code.clone()).collect(),
                    )
                };
                measurements.push(json!({"round":round,"method":method,"case":case.id,"expected_valid":case.expected_valid,"accepted":accepted,"elapsed_ms":start.elapsed().as_secs_f64()*1000.0,"solver_queries":queries,"cache_hits":hits,"diagnostic_codes":codes}));
            }
        }
    }
    let mut summaries = Vec::new();
    for method in methods {
        let samples = measurements
            .iter()
            .filter(|m| m["method"] == method)
            .collect::<Vec<_>>();
        let mut totals = (0..rounds)
            .map(|round| {
                samples
                    .iter()
                    .filter(|m| m["round"] == round)
                    .map(|m| m["elapsed_ms"].as_f64().unwrap())
                    .sum::<f64>()
            })
            .collect::<Vec<_>>();
        totals.sort_by(f64::total_cmp);
        let median = if rounds % 2 == 1 {
            totals[rounds / 2]
        } else {
            (totals[rounds / 2 - 1] + totals[rounds / 2]) / 2.0
        };
        summaries.push(json!({"method":method,"median_workload_ms":median,"min_workload_ms":totals[0],"max_workload_ms":totals[rounds-1],"missed_regressions":samples.iter().filter(|m| m["expected_valid"] == false && m["accepted"] == true).count(),"false_rejections":samples.iter().filter(|m| m["expected_valid"] == true && m["accepted"] == false).count(),"solver_queries":samples.iter().map(|m| m["solver_queries"].as_u64().unwrap()).sum::<u64>(),"cache_hits":samples.iter().map(|m| m["cache_hits"].as_u64().unwrap()).sum::<u64>()}));
    }
    let cases = workload.cases.iter().zip(&sources).map(|(case, source)| json!({"id":case.id,"prompt":case.prompt,"expected_valid":case.expected_valid,"source_sha256":baseline::hash(source),"source_bytes":source.len(),"edited_functions":case.body_edits.keys().collect::<Vec<_>>()})).collect::<Vec<_>>();
    Ok(Ok(
        json!({"schema_version":1,"kind":"synthetic-feedback-workload","rounds":rounds,"workload_sha256":baseline::hash(text),"base_sha256":baseline::hash(base),"baseline_sha256":baseline::hash(protected),"solver":solver_version,"tool_version":env!("CARGO_PKG_VERSION"),"optimized_build":!cfg!(debug_assertions),"os":std::env::consts::OS,"architecture":std::env::consts::ARCH,"logical_cpus":std::thread::available_parallelism().map(|n|n.get()).unwrap_or(1),"cases":cases,"summaries":summaries,"measurements":measurements,"limitations":["fixed mutation/refactor corpus, not actual agent runs", "no token, model cost, or agent-success claims", "test-only mode includes static checks, contract-baseline checks and runtime contracts", "session cache is fresh at the start of each method/round", "timings include solver process startup; solver_queries exclude version probes"]}),
    ))
}
