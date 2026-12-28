//! Minimal LSP transport. All diagnostics use the same checker as the CLI.
use crate::syntax;
#[cfg(feature = "editor")]
mod recovery;
mod verification;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, BufRead, Write},
    sync::Mutex,
    thread,
};

const DOCUMENT_LIMIT: usize = 1_048_576;

fn send(output: &Mutex<impl Write>, value: Value) -> io::Result<()> {
    let body = serde_json::to_vec(&value)?;
    let mut output = output.lock().unwrap();
    write!(output, "Content-Length: {}\r\n\r\n", body.len())?;
    output.write_all(&body)?;
    output.flush()
}

fn receive(input: &mut impl BufRead) -> io::Result<Option<Value>> {
    let mut length = None;
    let mut header_bytes = 0;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 {
            if header_bytes == 0 {
                return Ok(None);
            }
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "incomplete LSP header",
            ));
        }
        header_bytes += line.len();
        if header_bytes > 8192 {
            return Err(io::Error::other("LSP header too large"));
        }
        if line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((key, value)) = line.split_once(':')
            && key.eq_ignore_ascii_case("Content-Length")
        {
            if length.is_some() {
                return Err(io::Error::other("duplicate Content-Length"));
            }
            length = Some(value.trim().parse::<usize>().map_err(io::Error::other)?);
        }
    }
    let length = length
        .filter(|n| *n <= DOCUMENT_LIMIT)
        .ok_or_else(|| io::Error::other("missing or oversized Content-Length"))?;
    let mut body = vec![0; length];
    input.read_exact(&mut body)?;
    Ok(Some(serde_json::from_slice(&body)?))
}

pub fn position(source: &str, byte: usize) -> Value {
    let mut byte = byte.min(source.len());
    while !source.is_char_boundary(byte) {
        byte -= 1;
    }
    let prefix = &source[..byte];
    let line = prefix.bytes().filter(|b| *b == b'\n').count();
    let character = prefix
        .rsplit('\n')
        .next()
        .unwrap_or("")
        .encode_utf16()
        .count();
    json!({"line":line,"character":character})
}

fn offset(source: &str, at: &Value) -> Option<usize> {
    let line = usize::try_from(at["line"].as_u64()?).ok()?;
    let column = usize::try_from(at["character"].as_u64()?).ok()?;
    let mut lines = source.split_inclusive('\n');
    let offset: usize = lines.by_ref().take(line).map(str::len).sum();
    let text = lines.next()?;
    let mut units = 0;
    let (byte, _) = text.char_indices().find(|(_, c)| {
        let found = units == column;
        units += c.len_utf16();
        found
    })?;
    Some(offset + byte)
}

fn hover(source: &str, at: &Value) -> Option<Value> {
    let pos = offset(source, at)?;
    let program = syntax::parse(source).ok()?;
    let tokens = syntax::tokenize(source, false, false).ok()?;
    let token = tokens
        .iter()
        .find(|t| t.start <= pos && pos < t.start + t.text.len())?;
    let function = program.functions.iter().find(|f| {
        f.name == token.text
            && (token.start == f.name_start
                || source[token.start + token.text.len()..]
                    .trim_start()
                    .starts_with('('))
    })?;
    let docs = crate::comments::collect(source).ok()?;
    let lines = docs.declarations.get(&function.span.start)?;
    let value = lines
        .iter()
        .map(|line| line[3..].trim_start())
        .collect::<Vec<_>>()
        .join("\n");
    Some(json!({"contents":{"kind":"plaintext","value":value}}))
}

fn call_sites(expr: &syntax::Expr, name: &str, sites: &mut Vec<usize>) {
    use syntax::Kind;
    match &expr.kind {
        Kind::Call(callee, args) => {
            if callee == name {
                sites.push(expr.start);
            }
            for arg in args {
                call_sites(arg, name, sites);
            }
        }
        Kind::Binary(_, a, b) => {
            call_sites(a, name, sites);
            call_sites(b, name, sites);
        }
        Kind::If(cond, yes, no) => {
            for child in [cond, yes, no] {
                call_sites(child, name, sites);
            }
        }
        Kind::Match(input, arms) => {
            call_sites(input, name, sites);
            for arm in arms.iter() {
                call_sites(&arm.body, name, sites);
            }
        }
        Kind::Not(child) | Kind::Construct(_, Some(child)) => call_sites(child, name, sites),
        Kind::Name(_) | Kind::Bool(_) | Kind::Number(_) | Kind::Construct(_, None) => {}
    }
}

fn function_request(method: &str, source: &str, params: &Value) -> Option<Value> {
    let mut program = syntax::parse(source).ok()?;
    if method == "textDocument/completion" {
        return Some(Value::Array(program.functions.iter().map(|f|
            json!({"label":f.name,"kind":3,"detail":&source[f.span.start..f.header_end]})
        ).collect()));
    }
    crate::engine::validate(&mut program).ok()?;
    let pos = offset(source, &params["position"])?;
    let tokens = syntax::tokenize(source, false, false).ok()?;
    let token = tokens
        .iter()
        .find(|t| t.start <= pos && pos < t.start + t.text.len())?;
    let name = token.text;
    let declaration = program
        .functions
        .iter()
        .find(|f| f.name == name)?
        .name_start;
    let mut sites = vec![declaration];
    for f in &program.functions {
        for expr in f.requires.iter().chain(&f.ensures).chain([&f.body]) {
            call_sites(expr, name, &mut sites);
        }
    }
    for test in &program.tests {
        call_sites(&test.body, name, &mut sites);
    }
    for start in &mut sites[1..] {
        let index = tokens.partition_point(|t| t.start < *start);
        *start = tokens[index..].iter().find(|t| t.text != "(")?.start;
    }
    if !sites.contains(&token.start) {
        return None;
    }
    let uri = params["textDocument"]["uri"].as_str()?;
    if method == "textDocument/definition" {
        return Some(
            json!({"uri":uri,"range":{"start":position(source,declaration),"end":position(source,declaration+name.len())}}),
        );
    }
    sites.sort_unstable();
    let mut previous = 0;
    let mut line = 0;
    let mut column = 0;
    let mut range = |start: usize| {
        for c in source[previous..start].chars() {
            if c == '\n' {
                line += 1;
                column = 0;
            } else {
                column += c.len_utf16();
            }
        }
        previous = start;
        json!({"start":{"line":line,"character":column},"end":{"line":line,"character":column+name.len()}})
    };
    match method {
        "textDocument/references" => {
            let include = params["context"]["includeDeclaration"] == true;
            Some(Value::Array(
                sites
                    .into_iter()
                    .filter(|&start| include || start != declaration)
                    .map(|start| json!({"uri":uri,"range":range(start)}))
                    .collect(),
            ))
        }
        "textDocument/rename" => {
            let new = params["newName"].as_str()?;
            if new.is_empty()
                || !new.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                || syntax::Case::named(new).is_some()
                || new == "match"
            {
                return None;
            }
            let size = (source.len() - sites.len() * name.len())
                .checked_add(sites.len().checked_mul(new.len())?)?;
            if size > DOCUMENT_LIMIT {
                return None;
            }
            let mut candidate = String::with_capacity(size);
            let mut cursor = 0;
            for &start in &sites {
                candidate.push_str(&source[cursor..start]);
                candidate.push_str(new);
                cursor = start + name.len();
            }
            candidate.push_str(&source[cursor..]);
            crate::engine::validate(&mut syntax::parse(&candidate).ok()?).ok()?;
            let edits = sites
                .into_iter()
                .map(|start| json!({"range":range(start),"newText":new}))
                .collect::<Vec<_>>();
            Some(json!({"changes":{(uri):edits}}))
        }
        _ => None,
    }
}

fn publish(output: &Mutex<impl Write>, uri: &str, version: i64, source: &str) -> io::Result<()> {
    let error = syntax::parse(source)
        .and_then(|mut program| crate::engine::validate(&mut program))
        .err();
    let diagnostics: Vec<Value> = error.iter().map(|d| {
        let mut message = d.message.clone();
        if let Some(help) = d.help() {
            message.push_str(&format!("\nHelp: {help}"));
        }
        json!({"range":{"start":position(source,d.start),"end":position(source,d.end)},"severity":1,"code":d.code,"source":"gilt","message":message,"data":d})
    }).collect();
    send(
        output,
        json!({"jsonrpc":"2.0","method":"textDocument/publishDiagnostics","params":{"uri":uri,"version":version,"diagnostics":diagnostics}}),
    )
}

pub fn serve(input: impl BufRead, output: impl Write + Send) -> io::Result<()> {
    let output = Mutex::new(output);
    thread::scope(|scope| dispatch(scope, input, &output))
}

fn dispatch<'s>(
    scope: &'s thread::Scope<'s, '_>,
    mut input: impl BufRead,
    output: &'s Mutex<impl Write + Send>,
) -> io::Result<()> {
    let mut proofs = verification::Proofs::default();
    let mut documents: BTreeMap<String, (i64, String)> = BTreeMap::new();
    #[cfg(feature = "editor")]
    let mut recovery = recovery::Index::new()?;
    let mut shutdown = false;
    while let Some(message) = receive(&mut input)? {
        let id = message.get("id");
        let method = message["method"].as_str().unwrap_or("");
        let params = &message["params"];
        if method == "exit" {
            return if shutdown {
                Ok(())
            } else {
                Err(io::Error::other("LSP exit before shutdown"))
            };
        }
        if shutdown {
            if let Some(id) = id {
                send(
                    output,
                    json!({"jsonrpc":"2.0","id":id,"error":{"code":-32600,"message":"server has shut down"}}),
                )?;
            }
            continue;
        }
        match method {
            "initialize" => {
                if let Some(id) = id {
                    send(
                        output,
                        json!({"jsonrpc":"2.0","id":id,"result":{"capabilities":{"experimental":{"giltVerify":true},"positionEncoding":"utf-16","textDocumentSync":{"openClose":true,"change":1},"documentFormattingProvider":true,"documentSymbolProvider":true,"hoverProvider":true,"definitionProvider":true,"referencesProvider":true,"renameProvider":true,"completionProvider":{}},"serverInfo":{"name":"gilt","version":env!("CARGO_PKG_VERSION")}}}),
                    )?;
                }
            }
            "gilt/verify" => {
                if let Some(id) = id {
                    proofs.start(scope, output, id, params, &documents)?;
                }
            }
            "$/cancelRequest" => {
                proofs.cancel(output, Some(&params["id"]))?;
            }
            "shutdown" => {
                proofs.cancel(output, None)?;
                shutdown = true;
                if let Some(id) = id {
                    send(output, json!({"jsonrpc":"2.0","id":id,"result":null}))?;
                }
            }
            "textDocument/didOpen" | "textDocument/didChange" => {
                let document = &params["textDocument"];
                let Some(uri) = document["uri"].as_str() else {
                    continue;
                };
                let Some(version) = document["version"].as_i64() else {
                    continue;
                };
                if documents.get(uri).is_some_and(|(old, _)| version <= *old) {
                    continue;
                }
                let text = if method == "textDocument/didOpen" {
                    document["text"].as_str()
                } else {
                    // Only full-document synchronization is advertised.
                    params["contentChanges"]
                        .as_array()
                        .and_then(|changes| changes.last())
                        .filter(|c| c.get("range").is_none())
                        .and_then(|c| c["text"].as_str())
                };
                if let Some(text) = text {
                    proofs.invalidate(output, uri)?;
                    #[cfg(feature = "editor")]
                    recovery.update(uri, documents.get(uri).map(|(_, text)| text.as_str()), text);
                    documents.insert(uri.into(), (version, text.into()));
                    publish(output, uri, version, text)?;
                }
            }
            "textDocument/didClose" => {
                if let Some(uri) = params["textDocument"]["uri"].as_str() {
                    proofs.invalidate(output, uri)?;
                    documents.remove(uri);
                    #[cfg(feature = "editor")]
                    recovery.close(uri);
                    send(
                        output,
                        json!({"jsonrpc":"2.0","method":"textDocument/publishDiagnostics","params":{"uri":uri,"diagnostics":[]}}),
                    )?;
                }
            }
            "textDocument/documentSymbol"
            | "textDocument/formatting"
            | "textDocument/hover"
            | "textDocument/definition"
            | "textDocument/references"
            | "textDocument/rename"
            | "textDocument/completion" => {
                if let Some(id) = id {
                    let source = params["textDocument"]["uri"]
                        .as_str()
                        .and_then(|uri| documents.get(uri))
                        .map(|(_, s)| s);
                    let result = match source {
                        Some(source) if method == "textDocument/hover" => {
                            json!({"jsonrpc":"2.0","id":id,"result":hover(source,&params["position"])})
                        }
                        Some(source) if method == "textDocument/documentSymbol" => {
                            let symbols = syntax::parse(source).ok().map(|program| {
                                program.functions.iter().map(|f| {
                                    let name_end = f.name_start + f.name.len();
                                    json!({
                                        "name": f.name,
                                        "kind": 12,
                                        "detail": source[name_end..f.header_end],
                                        "range": {"start": position(source, f.span.start), "end": position(source, f.span.end)},
                                        "selectionRange": {"start": position(source, f.name_start), "end": position(source, name_end)}
                                    })
                                }).collect::<Vec<_>>()
                            });
                            #[cfg(feature = "editor")]
                            let symbols = symbols.or_else(|| {
                                recovery.symbols(params["textDocument"]["uri"].as_str()?, source)
                            });
                            json!({"jsonrpc":"2.0","id":id,"result":symbols})
                        }
                        Some(source) if method != "textDocument/formatting" => {
                            json!({"jsonrpc":"2.0","id":id,"result":function_request(method,source,params)})
                        }
                        Some(source) => match syntax::format(source) {
                            Ok(text) => {
                                json!({"jsonrpc":"2.0","id":id,"result":[{"range":{"start":{"line":0,"character":0},"end":position(source,source.len())},"newText":text}]})
                            }
                            Err(d) => {
                                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32603,"message":d.message}})
                            }
                        },
                        None => {
                            json!({"jsonrpc":"2.0","id":id,"error":{"code":-32602,"message":"document is not open"}})
                        }
                    };
                    send(output, result)?;
                }
            }
            _ => {
                if let Some(id) = id {
                    send(
                        output,
                        json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"method not supported"}}),
                    )?;
                }
            }
        }
    }
    Ok(())
}
