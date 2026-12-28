use crate::{
    engine,
    lsp::{Encoding, documents::file_path},
    symbolic::{ProofMode, ProofRun},
    syntax,
};
use serde_json::{Value, json};
use std::{fs, io::Read};

pub(super) fn replay(uri: &str, source: &str, mode: ProofMode, project: bool) -> Value {
    let Some(path) = file_path(uri) else {
        return json!({"saved":false,"message":"Save this document to a local file before replaying it."});
    };
    let mut bytes = Vec::new();
    if !fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() == source.len() as u64)
        || fs::File::open(&path)
            .and_then(|file| file.take(source.len() as u64 + 1).read_to_end(&mut bytes))
            .is_err()
        || bytes != source.as_bytes()
    {
        return json!({"saved":false,"message":"The CLI reads the file on disk. Save this revision and verify again before replaying it."});
    }
    let command = if project { "verify" } else { "prove" };
    let mut argv = vec!["gilt", command, path.to_str().unwrap(), "--json"];
    if mode == ProofMode::Modular {
        argv.push("--modular");
    }
    let message = if project {
        "The CLI also checks formatting, lint and examples."
    } else {
        "The CLI also runs examples. The editor proves functions only."
    };
    json!({"saved":true,"argv":argv,"message":message})
}

fn exact(value: &mut Value) {
    match value {
        Value::Number(n) => *value = Value::String(n.to_string()),
        Value::Object(fields) => fields.values_mut().for_each(exact),
        _ => {}
    }
}

pub(super) fn diagnostics(
    uri: &str,
    source: &str,
    encoding: Encoding,
    run: &ProofRun,
) -> Vec<Value> {
    if run.report.diagnostics.is_empty() {
        return Vec::new();
    }
    let program = syntax::parse(source).unwrap_or_default();
    let range = |start, end| json!({"start":encoding.position(source,start),"end":encoding.position(source,end)});
    let mut diagnostics = Vec::new();
    for (index, d) in run.report.diagnostics.iter().enumerate() {
        let mut detail = json!({
            "uri":uri,"range":range(d.start,d.end),"code":d.code,"message":d.message,
            "expression":source.get(d.start..d.end)
        });
        if let Some(inputs) = &d.counterexample {
            detail["counterexample"] = json!(inputs);
            exact(&mut detail["counterexample"]);
        }
        let enclosing = program.functions.iter().find(|f| f.span.contains(&d.start));
        if let Some(owner) = run
            .counterexample_owners
            .get(&index)
            .or_else(|| enclosing.map(|f| &f.name))
        {
            detail["function"] = json!(owner);
        }
        if let Some(f) = enclosing {
            let callees = match d.code.as_str() {
                "contract-insufficient" | "dependency-unverified" => engine::dependencies(f),
                "precondition" => syntax::tokenize(&source[d.start..d.end], false, true)
                    .ok()
                    .and_then(|tokens| {
                        tokens
                            .iter()
                            .find(|t| t.text != "(")
                            .map(|t| t.text.to_owned())
                    })
                    .into_iter()
                    .collect(),
                _ => Default::default(),
            };
            let contracts = program.functions.iter()
                .filter(|callee| callees.contains(&callee.name) && callee.name != f.name)
                .chain([f])
                .map(|contract| json!({
                    "location":{"uri":uri,"range":range(contract.span.start,contract.header_end)},
                    "message":&source[contract.span.start..contract.header_end]
                })).collect::<Vec<_>>();
            detail["relatedInformation"] = Value::Array(contracts);
        }
        diagnostics.push(detail);
    }
    diagnostics
}
