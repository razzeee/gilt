use crate::{Diagnostic, baseline, chunks, engine, symbolic, syntax};
use serde_json::{Value, json};
use std::fs;

const MAX_EXAMPLES: usize = 16;

fn candidate(
    source: &str,
    protected: &str,
    name: &str,
    start: usize,
    end: usize,
) -> Result<syntax::Program, Diagnostic> {
    let mut program = syntax::parse(source)?;
    if !program
        .functions
        .iter()
        .any(|f| f.name == name && f.body.start == start && f.body.end == end)
    {
        return Err(Diagnostic::new(
            "preview-scope",
            "supply one body expression",
            start,
            end,
        ));
    }
    engine::typecheck(&mut program)?;
    baseline::compare(&program, protected)?;
    Ok(program)
}

struct Request<'a> {
    name: &'a str,
    expected: &'a str,
    prove: bool,
    reuse: bool,
    bodies: Vec<&'a str>,
}

fn preview(request: Request<'_>, source: &str, protected: &str) -> Result<Value, Diagnostic> {
    let Request {
        name,
        expected,
        prove,
        reuse,
        bodies,
    } = request;
    let hash = baseline::hash(source);
    if hash != expected {
        return Err(Diagnostic::new(
            "stale-source",
            "source SHA-256 differs from --expect",
            0,
            0,
        ));
    }
    let base = syntax::parse(source)?;
    baseline::compare(&base, protected)?;
    let function = base
        .functions
        .iter()
        .find(|f| f.name == name)
        .ok_or_else(|| {
            Diagnostic::new("unknown-function", format!("no function `{name}`"), 0, 0)
        })?;
    let body = &function.body;
    if function.derived_body() {
        return Err(Diagnostic::new(
            "preview-scope",
            "add an explicit body before previewing edits",
            body.start,
            body.end,
        ));
    }
    let affected = chunks::impacted(&base, &[name.to_owned()]);
    let mut verifier = symbolic::Verifier::new(&symbolic::solver_path());
    let mut examples: Vec<(String, engine::Env)> = Vec::new();
    let mut attempts = Vec::new();
    let mut proofs = 0;
    let mut status = if prove { "unverified" } else { "checked" };
    for (index, replacement) in bodies.iter().enumerate() {
        let mut text = source.to_owned();
        text.replace_range(body.start..body.end, replacement);
        let mut attempt = json!({"index":index,"candidate_sha256":baseline::hash(&text)});
        let program = match candidate(
            &text,
            protected,
            name,
            body.start,
            body.start + replacement.len(),
        ) {
            Ok(p) => p,
            Err(e) => {
                attempt["status"] = json!("invalid");
                attempt["diagnostics"] = json!([e]);
                attempts.push(attempt);
                if !prove {
                    status = "invalid";
                }
                continue;
            }
        };
        if !prove {
            attempt["status"] = json!("proof-pending");
        } else if let Some(error) = examples.iter().find_map(|(owner, inputs)| {
            let function = program.functions.iter().find(|f| f.name == *owner)?;
            let mut error = engine::replay(function, inputs, &program)?;
            if error.code == "execution-limit" {
                return None;
            }
            error.counterexample = Some(inputs.clone());
            Some(error)
        }) {
            attempt["status"] = json!("rejected-by-replay");
            attempt["diagnostics"] = json!([error]);
        } else {
            proofs += 1;
            let run = verifier.prove(&text, Some(protected));
            let report = run.report;
            if reuse {
                for (index, owner) in run
                    .counterexample_owners
                    .into_iter()
                    .take(MAX_EXAMPLES - examples.len())
                {
                    if let Some(inputs) = &report.diagnostics[index].counterexample {
                        examples.push((owner, inputs.clone()));
                    }
                }
            }
            if report.status == "passed" {
                status = "verified";
            }
            attempt["status"] = json!(if status == "verified" {
                "verified"
            } else {
                "unverified"
            });
            attempt["diagnostics"] = json!(report.diagnostics);
            attempt["solver_queries"] = json!(report.solver_queries);
            attempt["tests_passed"] = json!(report.tests_passed);
        }
        attempts.push(attempt);
        if status == "verified" {
            break;
        }
    }
    Ok(
        json!({"status":status,"source_sha256":hash,"baseline_sha256":baseline::hash(protected),
        "function":name,"start":body.start,"end":body.end,"affected":affected,"attempts":attempts,
        "proof_attempts":proofs,"retained_examples":examples.len()}),
    )
}

pub fn run(args: &[String]) -> Result<bool, Box<dyn std::error::Error>> {
    if args.len() < 10
        || args[2] != "--function"
        || args[4] != "--baseline"
        || args[6] != "--expect"
    {
        return Err("invalid preview arguments; see --help".into());
    }
    let mut options = args[8..].iter();
    let mut request = Request {
        name: &args[3],
        expected: &args[7],
        prove: false,
        reuse: true,
        bodies: Vec::new(),
    };
    while let Some(flag) = options.next() {
        match flag.as_str() {
            "--body" => request
                .bodies
                .push(options.next().ok_or("missing expression")?.trim()),
            "--prove" => request.prove = true,
            "--no-replay" => request.reuse = false,
            "--json" => (),
            _ => return Err(format!("unknown preview option `{flag}`").into()),
        }
    }
    if request.bodies.is_empty() {
        return Err("preview requires --body".into());
    }
    let report = match crate::read_source(args[1].as_ref())? {
        Ok(source) => preview(request, &source, &fs::read_to_string(&args[5])?),
        Err(error) => Err(error.diagnostic),
    }
    .unwrap_or_else(|e| json!({"status":"invalid","diagnostics":[e]}));
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(matches!(
        report["status"].as_str(),
        Some("checked" | "verified")
    ))
}
