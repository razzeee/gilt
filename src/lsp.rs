//! Minimal LSP transport. All diagnostics use the same checker as the CLI.
use crate::syntax;
mod imports;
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
    Encoding::Utf16.position(source, byte)
}

#[derive(Clone, Copy, serde::Serialize)]
enum Encoding {
    #[serde(rename = "utf-8")]
    Utf8,
    #[serde(rename = "utf-16")]
    Utf16,
    #[serde(rename = "utf-32")]
    Utf32,
}

impl Encoding {
    fn negotiate(params: &Value) -> Self {
        params["capabilities"]["general"]["positionEncodings"]
            .as_array()
            .into_iter()
            .flatten()
            .find_map(|value| match value.as_str()? {
                "utf-8" => Some(Self::Utf8),
                "utf-16" => Some(Self::Utf16),
                "utf-32" => Some(Self::Utf32),
                _ => None,
            })
            .unwrap_or(Self::Utf16)
    }

    fn width(self, c: char) -> usize {
        match self {
            Self::Utf8 => c.len_utf8(),
            Self::Utf16 => c.len_utf16(),
            Self::Utf32 => 1,
        }
    }

    fn position(self, source: &str, byte: usize) -> Value {
        let byte = source.floor_char_boundary(byte);
        let prefix = &source[..byte];
        let line = prefix.bytes().filter(|b| *b == b'\n').count();
        let text = prefix.rsplit('\n').next().unwrap();
        let text = if source[byte..].starts_with('\n') {
            text.strip_suffix('\r').unwrap_or(text)
        } else {
            text
        };
        let character: usize = text.chars().map(|c| self.width(c)).sum();
        json!({"line":line,"character":character})
    }

    fn offset(self, source: &str, at: &Value) -> Option<usize> {
        let line = usize::try_from(at["line"].as_u64()?).ok()?;
        let column = usize::try_from(at["character"].as_u64()?).ok()?;
        let mut lines = source.split_inclusive('\n');
        let offset: usize = lines.by_ref().take(line).map(str::len).sum();
        let text = lines.next()?;
        let mut units = 0;
        let (byte, _) = text.char_indices().find(|(_, c)| {
            let found = units == column;
            units += self.width(*c);
            found
        })?;
        Some(offset + byte)
    }
}

fn hover(source: &str, at: &Value, encoding: Encoding) -> Option<Value> {
    let pos = encoding.offset(source, at)?;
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

fn calls(program: &syntax::Program, tokens: &[syntax::Token], name: &str) -> Option<Vec<usize>> {
    let mut sites = vec![];
    for f in &program.functions {
        for expr in f.requires.iter().chain(&f.ensures).chain([&f.body]) {
            call_sites(expr, name, &mut sites);
        }
    }
    for test in &program.tests {
        call_sites(&test.body, name, &mut sites);
    }
    for start in &mut sites {
        let index = tokens.partition_point(|t| t.start < *start);
        *start = tokens[index..].iter().find(|t| t.text != "(")?.start;
    }
    Some(sites)
}

fn symbols(program: &syntax::Program, source: &str, encoding: Encoding) -> Vec<Value> {
    program.functions.iter().map(|f| {
        let name_end = f.name_start + f.name.len();
        json!({
            "name": f.name,
            "kind": 12,
            "detail": source[name_end..f.header_end],
            "range": {"start": encoding.position(source, f.span.start), "end": encoding.position(source, f.span.end)},
            "selectionRange": {"start": encoding.position(source, f.name_start), "end": encoding.position(source, name_end)}
        })
    }).collect()
}

fn ranges(source: &str, encoding: Encoding, width: usize) -> impl FnMut(usize) -> Value + '_ {
    let mut previous = 0;
    let mut line = 0;
    let mut column = 0;
    move |start: usize| {
        for c in source[previous..start].chars() {
            if c == '\n' {
                line += 1;
                column = 0;
            } else {
                column += encoding.width(c);
            }
        }
        previous = start;
        json!({"start":{"line":line,"character":column},"end":{"line":line,"character":column+width}})
    }
}

fn function_request(
    method: &str,
    source: &str,
    params: &Value,
    encoding: Encoding,
    #[cfg(feature = "editor")] recovery: &recovery::Index,
) -> Option<Value> {
    let uri = params["textDocument"]["uri"].as_str()?;
    #[cfg(feature = "editor")]
    let recovered;
    let (mut program, input) = match syntax::parse(source) {
        Ok(program) => (program, source),
        #[cfg(feature = "editor")]
        Err(_)
            if matches!(
                method,
                "textDocument/definition"
                    | "textDocument/references"
                    | "textDocument/documentSymbol"
            ) =>
        {
            recovered = recovery.recover(uri, source)?;
            (syntax::parse(&recovered).ok()?, recovered.as_str())
        }
        Err(_) => return None,
    };
    if method == "textDocument/documentSymbol" {
        return Some(Value::Array(symbols(&program, source, encoding)));
    }
    if method == "textDocument/completion" {
        return Some(Value::Array(program.functions.iter().map(|f|
            json!({"label":f.name,"kind":3,"detail":&source[f.span.start..f.header_end]})
        ).collect()));
    }
    crate::engine::validate(&mut program).ok()?;
    let pos = encoding.offset(source, &params["position"])?;
    let tokens = syntax::tokenize(input, false, false).ok()?;
    let token = tokens
        .iter()
        .find(|t| t.start <= pos && pos < t.start + t.text.len())?;
    let name = token.text;
    let declaration = program
        .functions
        .iter()
        .find(|f| f.name == name)?
        .name_start;
    let mut sites = calls(&program, &tokens, name)?;
    sites.push(declaration);
    if !sites.contains(&token.start) {
        return None;
    }
    if method == "textDocument/definition" {
        return Some(
            json!({"uri":uri,"range":{"start":encoding.position(source,declaration),"end":encoding.position(source,declaration+name.len())}}),
        );
    }
    sites.sort_unstable();
    let mut range = ranges(source, encoding, name.len());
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

fn publish(
    output: &Mutex<impl Write>,
    uri: &str,
    version: i64,
    source: &str,
    encoding: Encoding,
) -> io::Result<()> {
    let error = syntax::parse(source)
        .and_then(|mut program| crate::engine::validate(&mut program))
        .err();
    let diagnostics: Vec<Value> = error.iter().map(|d| {
        let mut message = d.message.clone();
        if let Some(help) = d.help() {
            message.push_str(&format!("\nHelp: {help}"));
        }
        json!({"range":{"start":encoding.position(source,d.start),"end":encoding.position(source,d.end)},"severity":1,"code":d.code,"source":"gilt","message":message,"data":d})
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
    let mut encoding = Encoding::Utf16;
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
                    encoding = Encoding::negotiate(params);
                    send(
                        output,
                        json!({"jsonrpc":"2.0","id":id,"result":{"capabilities":{"experimental":{"giltVerify":true},"positionEncoding":encoding,"textDocumentSync":{"openClose":true,"change":1},"workspace":{"fileOperations":{"didRename":{"filters":[{"scheme":"file","pattern":{"glob":"**/*.{gilt,proof,json}"}}]}}},"documentFormattingProvider":true,"documentSymbolProvider":true,"hoverProvider":true,"definitionProvider":true,"referencesProvider":true,"renameProvider":true,"completionProvider":{}},"serverInfo":{"name":"gilt","version":env!("CARGO_PKG_VERSION")}}}),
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
                    publish(output, uri, version, text, encoding)?;
                }
            }
            "workspace/didRenameFiles" => {
                for file in params["files"].as_array().into_iter().flatten() {
                    if let (Some(old), Some(new)) =
                        (file["oldUri"].as_str(), file["newUri"].as_str())
                        && let Some(document) = documents.remove(old)
                    {
                        proofs.invalidate(output, old)?;
                        #[cfg(feature = "editor")]
                        recovery.close(old);
                        if !documents.contains_key(new) {
                            #[cfg(feature = "editor")]
                            recovery.update(new, None, &document.1);
                            documents.insert(new.into(), document);
                        }
                        send(
                            output,
                            json!({"jsonrpc":"2.0","method":"textDocument/publishDiagnostics","params":{"uri":old,"diagnostics":[]}}),
                        )?;
                    }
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
                            json!({"jsonrpc":"2.0","id":id,"result":hover(source,&params["position"],encoding)})
                        }
                        Some(source) if method != "textDocument/formatting" => {
                            let result = imports::navigate(
                                method,
                                params,
                                encoding,
                                &documents,
                                #[cfg(feature = "editor")]
                                &recovery,
                            )
                            .or_else(|| {
                                function_request(
                                    method,
                                    source,
                                    params,
                                    encoding,
                                    #[cfg(feature = "editor")]
                                    &recovery,
                                )
                            });
                            json!({"jsonrpc":"2.0","id":id,"result":result})
                        }
                        Some(source) => match syntax::format(source) {
                            Ok(text) => {
                                json!({"jsonrpc":"2.0","id":id,"result":[{"range":{"start":{"line":0,"character":0},"end":encoding.position(source,source.len())},"newText":text}]})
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
