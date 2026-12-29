mod certificate;

use super::{Expr, Kind, Program, ProofMode, Type, baseline, engine, queries};
use crate::{Diagnostic, chunks, compiler_sha256, syntax};
use serde::Serialize;
use serde_json::{Value, json};
use std::{error::Error, fs, path::Path};

#[derive(Serialize, serde::Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Bundle {
    schema_version: u32,
    fragment: String,
    semantics: String,
    proof_mode: String,
    producer_sha256: String,
    source_sha256: String,
    baseline_sha256: String,
    function: String,
    admission: String,
    violation: String,
}

impl Bundle {
    fn check(&self, bytes: &[u8]) -> Result<(), Box<dyn Error>> {
        if bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
            return Err("expected a Boolean obligation object".into());
        }
        let actual: Bundle = serde_json::from_slice(bytes)?;
        self.compare(&actual)
    }

    fn compare(&self, actual: &Bundle) -> Result<(), Box<dyn Error>> {
        if actual == self {
            return Ok(());
        }
        let expected = serde_json::to_value(self)?;
        let supplied = serde_json::to_value(actual)?;
        let fields = expected
            .as_object()
            .unwrap()
            .iter()
            .filter(|(key, value)| supplied[*key] != **value)
            .map(|(key, _)| key.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        Err(format!("obligation mismatch for `{}`: {fields}", self.function).into())
    }
}

fn boolean(expr: &Expr) -> bool {
    expr.ty == Some(Type::Bool)
        && match &expr.kind {
            Kind::Name(_) | Kind::Bool(_) => true,
            Kind::Not(a) => boolean(a),
            Kind::Binary(_, a, b) => boolean(a) && boolean(b),
            Kind::If(c, a, b) => boolean(c) && boolean(a) && boolean(b),
            _ => false,
        }
}

fn reconstruct(
    source: &str,
    reviewed: &str,
    name: &str,
    report: &mut Value,
) -> Result<(Bundle, Program, usize), Box<dyn Error>> {
    let mut explain = |d: Diagnostic| {
        report["diagnostic"] = json!(d);
        format!("{}: {} at {}", d.code, d.message, d.location(source))
    };
    let mut program = syntax::parse(source).map_err(&mut explain)?;
    engine::validate(&mut program).map_err(&mut explain)?;
    program
        .reject_uncompiled_integers("proof obligation")
        .map_err(&mut explain)?;
    baseline::compare(&program, reviewed).map_err(explain)?;
    let index = program
        .functions
        .iter()
        .position(|f| f.name == name)
        .ok_or_else(|| format!("unknown function `{name}`"))?;
    let function = &program.functions[index];
    report["function"] = json!(function.name);
    if function.returns != Type::Bool
        || function.params.iter().any(|(_, ty)| *ty != Type::Bool)
        || !function
            .requires
            .iter()
            .chain(&function.ensures)
            .chain([&function.body])
            .all(boolean)
    {
        return Err(format!(
            "unsupported function `{name}`: expected only Boolean expressions without calls"
        )
        .into());
    }
    let (admission, violation, _) = queries(&program, function, ProofMode::Inline)?;
    let bundle = Bundle {
        schema_version: 1,
        fragment: "boolean".into(),
        semantics: baseline::SEMANTICS.into(),
        proof_mode: "inline".into(),
        producer_sha256: compiler_sha256()?.into(),
        source_sha256: baseline::hash(source),
        baseline_sha256: baseline::hash(reviewed),
        function: name.into(),
        admission,
        violation,
    };
    Ok((bundle, program, index))
}

fn execute(args: &[String], report: &mut Value) -> Result<(), Box<dyn Error>> {
    let (file, options) = args.split_first().ok_or("expected a source file")?;
    let (mut function, mut baseline, mut action) = (None, None, None);
    let mut json = false;
    let mut options = options.iter();
    while let Some(key) = options.next() {
        let mut value = || {
            options
                .next()
                .filter(|v| !v.starts_with("--"))
                .ok_or_else(|| format!("expected a value for `{key}`"))
        };
        match key.as_str() {
            "--json" if !json => json = true,
            "--function" if function.is_none() => function = Some(value()?),
            "--baseline" if baseline.is_none() => baseline = Some(value()?),
            "--out" | "--check" | "--generate" | "--replay" if action.is_none() => {
                action = Some((key, value()?))
            }
            _ => return Err(format!("unknown or duplicate option `{key}`").into()),
        }
    }
    let (mode, path) =
        action.ok_or("expected --out, --check, --generate or --replay with a file")?;
    if matches!(mode.as_str(), "--generate" | "--replay") {
        certificate::describe(report, mode);
    }
    let source = crate::read_source(Path::new(file))?.map_err(|error| {
        let d = error.diagnostic;
        report["diagnostic"] = json!(d);
        report["source_sha256"] = json!(error.sha256);
        format!("{}: {} at {}", d.code, d.message, d.location(&error.prefix))
    })?;
    let (bundle, program, index) = reconstruct(
        &source,
        &fs::read_to_string(baseline.ok_or("expected --baseline <trusted-file>")?)?,
        function.ok_or("expected --function NAME")?,
        report,
    )?;
    report["source_sha256"] = json!(bundle.source_sha256);
    report["baseline_sha256"] = json!(bundle.baseline_sha256);
    report["compiler_sha256"] = json!(bundle.producer_sha256);
    if matches!(mode.as_str(), "--generate" | "--replay") {
        return certificate::run(
            bundle,
            &source,
            &program,
            &program.functions[index],
            mode,
            Path::new(path),
            report,
        );
    } else if mode == "--check" {
        let bytes = fs::read(path)?;
        report["bundle_sha256"] = json!(baseline::hash(&bytes));
        bundle.check(&bytes)?;
        report["status"] = json!("matched");
    } else {
        let bytes = serde_json::to_vec_pretty(&bundle)?;
        chunks::publish(Path::new(path), &bytes)?;
        report["bundle_sha256"] = json!(baseline::hash(bytes));
        report["status"] = json!("exported");
    }
    Ok(())
}

fn initial_report() -> Value {
    json!({
        "schema_version": 1, "evidence_kind": "boolean-obligation",
        "trust": ["reviewed baseline provenance", "parser and type checker",
                  "baseline comparison", "inline SMT translation"],
        "proof": "not_run", "certificate_replay": "not_run",
        "execution": "not_run", "translation_validation": "not_run"
    })
}

pub fn replay_report() -> Value {
    let mut report = initial_report();
    certificate::describe(&mut report, "--replay");
    report
}

pub fn run(args: &[String]) -> Result<bool, Box<dyn Error>> {
    let mut report = initial_report();
    if let Err(e) = execute(args, &mut report) {
        report["status"] = json!("failed");
        report["error"] = json!(e.to_string());
    }
    if args.iter().any(|s| s == "--json") {
        println!("{report}");
    } else if let Some(error) = report["error"].as_str() {
        eprintln!("gilt obligation: {error}");
    } else if report["evidence_kind"] == "boolean-certificate" {
        println!(
            "{}: Boolean certificate {} ({})",
            report["function"].as_str().unwrap(),
            report["status"].as_str().unwrap(),
            report["checker"].as_str().unwrap()
        );
    } else {
        println!(
            "{}: obligations {}; proof and certificate replay not run",
            report["function"].as_str().unwrap(),
            report["status"].as_str().unwrap()
        );
    }
    Ok(report["status"] != "failed")
}
