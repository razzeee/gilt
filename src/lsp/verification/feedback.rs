use crate::{
    engine,
    lsp::Encoding,
    symbolic::{ProofMode, ProofRun},
    syntax,
};
use serde_json::{Value, json};
use std::{fs, io::Read};

fn file_path(uri: &str) -> Option<String> {
    let path = uri.strip_prefix("file://")?;
    if !path.starts_with('/') || path.contains(['?', '#']) {
        return None;
    }
    let mut bytes = path.bytes();
    let mut decoded = Vec::new();
    while let Some(byte) = bytes.next() {
        decoded.push(if byte == b'%' {
            let high = char::from(bytes.next()?).to_digit(16)?;
            let low = char::from(bytes.next()?).to_digit(16)?;
            (high * 16 + low) as u8
        } else {
            byte
        });
    }
    String::from_utf8(decoded).ok()
}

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
    if project && mode == ProofMode::Inline {
        return json!({"saved":true,"argv":["gilt","verify",path,"--json"],"message":"The CLI also checks formatting, lint and examples."});
    }
    let mut argv = vec!["gilt", "prove", &path, "--json"];
    if mode == ProofMode::Modular {
        argv.push("--modular");
    }
    let message = if project {
        "The CLI runs modular proof without the project baseline. Run gilt verify separately for project checks."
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
                    .and_then(|tokens| tokens.first().map(|t| t.text.to_owned()))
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
