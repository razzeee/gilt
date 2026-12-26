//! Minimal LSP transport. All diagnostics use the same checker as the CLI.
use crate::{check, syntax};
#[cfg(feature = "editor")]
mod recovery;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, BufRead, Write},
};

fn send(output: &mut impl Write, value: Value) -> io::Result<()> {
    let body = serde_json::to_vec(&value)?;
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
        .filter(|n| *n <= 1_048_576)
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

fn hover(source: &str, at: &Value) -> Option<Value> {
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
    let pos = offset + byte;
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

fn publish(output: &mut impl Write, uri: &str, version: i64, source: &str) -> io::Result<()> {
    let report = check(source, false);
    let diagnostics: Vec<Value> = report.diagnostics.iter().map(|d| {
        let mut message = d.message.clone();
        if let Some(inputs) = &d.counterexample {
            message.push_str(&format!("\nCounterexample: {}", serde_json::to_string(inputs).unwrap()));
        }
        if let Some(help) = d.help() {
            message.push_str(&format!("\nHelp: {help}"));
        }
        let severity = if d.code == "verification-limit" { 2 } else { 1 };
        json!({"range":{"start":position(source,d.start),"end":position(source,d.end)},"severity":severity,"code":d.code,"source":"gilt","message":message,"data":d})
    }).collect();
    send(
        output,
        json!({"jsonrpc":"2.0","method":"textDocument/publishDiagnostics","params":{"uri":uri,"version":version,"diagnostics":diagnostics}}),
    )
}

pub fn serve(mut input: impl BufRead, mut output: impl Write) -> io::Result<()> {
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
                    &mut output,
                    json!({"jsonrpc":"2.0","id":id,"error":{"code":-32600,"message":"server has shut down"}}),
                )?;
            }
            continue;
        }
        match method {
            "initialize" => {
                if let Some(id) = id {
                    send(
                        &mut output,
                        json!({"jsonrpc":"2.0","id":id,"result":{"capabilities":{"positionEncoding":"utf-16","textDocumentSync":{"openClose":true,"change":1},"documentFormattingProvider":true,"documentSymbolProvider":true,"hoverProvider":true},"serverInfo":{"name":"gilt","version":env!("CARGO_PKG_VERSION")}}}),
                    )?;
                }
            }
            "shutdown" => {
                shutdown = true;
                if let Some(id) = id {
                    send(&mut output, json!({"jsonrpc":"2.0","id":id,"result":null}))?;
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
                    #[cfg(feature = "editor")]
                    recovery.update(uri, documents.get(uri).map(|(_, text)| text.as_str()), text);
                    documents.insert(uri.into(), (version, text.into()));
                    publish(&mut output, uri, version, text)?;
                }
            }
            "textDocument/didClose" => {
                if let Some(uri) = params["textDocument"]["uri"].as_str() {
                    documents.remove(uri);
                    #[cfg(feature = "editor")]
                    recovery.close(uri);
                    send(
                        &mut output,
                        json!({"jsonrpc":"2.0","method":"textDocument/publishDiagnostics","params":{"uri":uri,"diagnostics":[]}}),
                    )?;
                }
            }
            "textDocument/documentSymbol" | "textDocument/formatting" | "textDocument/hover" => {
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
                    send(&mut output, result)?;
                }
            }
            _ => {
                if let Some(id) = id {
                    send(
                        &mut output,
                        json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"method not supported"}}),
                    )?;
                }
            }
        }
    }
    Ok(())
}
