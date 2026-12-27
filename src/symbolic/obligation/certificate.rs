mod checker;

use super::{Bundle, Program, baseline, chunks, engine};
use crate::syntax::Function;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{error::Error, fs::File, io::Read, path::Path};

const FORMAT: &str = "boolean-split-v1";
const MAX_PARAMETERS: usize = 12;
const MAX_WORK: usize = 8 * 1024 * 1024;
const MAX_BYTES: usize = 4 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Certificate {
    format: String,
    obligation: Bundle,
    witness: Vec<bool>,
    steps: Vec<String>,
}

pub(super) fn describe(report: &mut Value, mode: &str) {
    report["evidence_kind"] = json!("boolean-certificate");
    report["fragment"] = json!("boolean");
    report["checker"] = json!(FORMAT);
    report["limits"] = json!({
        "parameters": MAX_PARAMETERS,
        "violation_bytes_times_cases": MAX_WORK,
        "certificate_bytes": MAX_BYTES
    });
    let trust = report["trust"].as_array_mut().unwrap();
    if mode == "--replay" {
        trust.extend([
            json!("source admission interpreter"),
            json!("Boolean split checker"),
        ]);
        report["certificate_replay"] = json!("failed");
    } else {
        trust.push(json!("source interpreter"));
    }
}

fn environment(function: &Function, input: &[bool]) -> engine::Env {
    function
        .params
        .iter()
        .zip(input)
        .map(|((name, _), value)| (name.clone(), engine::Value::Bool(*value)))
        .collect()
}

fn generate(
    bundle: Bundle,
    source: &str,
    program: &Program,
    function: &Function,
    report: &mut Value,
) -> Result<Certificate, String> {
    let width = function.params.len();
    let mut steps = Vec::new();
    let mut witness = None;
    for row in 0..1usize << width {
        let input: Vec<_> = (0..width).rev().map(|bit| row & (1 << bit) != 0).collect();
        let mut prefix: String = input.iter().map(|v| if *v { '1' } else { '0' }).collect();
        let mut env = environment(function, &input);
        if engine::admitted(function, &env, program).map_err(|d| d.message)? {
            if let Err(d) = engine::execute(function, &mut env, program) {
                report["counterexample"] = json!(environment(function, &input));
                report["diagnostic"] = json!(d);
                return Err(format!(
                    "{}: {} at {} for {}",
                    d.code,
                    d.message,
                    d.location(source),
                    report["counterexample"]
                ));
            }
            witness.get_or_insert(input);
        }
        steps.push(prefix.clone());
        while prefix.ends_with('1') {
            prefix.pop();
            steps.push(prefix.clone());
        }
    }
    Ok(Certificate {
        format: FORMAT.into(),
        obligation: bundle,
        witness: witness.ok_or("no input satisfies the preconditions")?,
        steps,
    })
}

pub(super) fn run(
    bundle: Bundle,
    source: &str,
    program: &Program,
    function: &Function,
    mode: &str,
    path: &Path,
    report: &mut Value,
) -> Result<(), Box<dyn Error>> {
    let width = function.params.len();
    if width > MAX_PARAMETERS || bundle.violation.len() > MAX_WORK >> width {
        return Err("Boolean certificate exceeds parameter or query work limit".into());
    }
    if mode == "--generate" {
        let proof = generate(bundle, source, program, function, report)?;
        let bytes = serde_json::to_vec(&proof)?;
        if bytes.len() > MAX_BYTES {
            return Err("certificate exceeds byte limit".into());
        }
        chunks::publish(path, &bytes)?;
        report["status"] = json!("generated");
        report["certificate_sha256"] = json!(baseline::hash(bytes));
    } else {
        let mut bytes = Vec::new();
        File::open(path)?
            .take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > MAX_BYTES {
            return Err("certificate exceeds byte limit".into());
        }
        report["certificate_sha256"] = json!(baseline::hash(&bytes));
        let proof: Certificate = serde_json::from_slice(&bytes)?;
        if proof.steps.len() >= 2 << width {
            return Err("unused proof steps".into());
        }
        if !serde_json::from_slice::<Value>(&bytes)?["obligation"].is_object() {
            return Err("expected a certificate object with an obligation object".into());
        }
        if proof.format != FORMAT {
            return Err("unsupported certificate format".into());
        }
        bundle.compare(&proof.obligation)?;
        if proof.witness.len() != width
            || !engine::admitted(function, &environment(function, &proof.witness), program)
                .map_err(|d| d.message)?
        {
            return Err("invalid admission witness".into());
        }
        checker::check(&bundle.violation, width, &proof.steps)?;
        report["certificate_replay"] = json!("passed");
        report["status"] = json!("replayed");
    }
    Ok(())
}
