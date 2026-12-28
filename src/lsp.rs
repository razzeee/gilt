//! Minimal LSP transport. All diagnostics use the same checker as the CLI.
use crate::syntax;
mod bindings;
mod documents;
mod imports;
mod lifecycle;
mod navigation;
#[cfg(feature = "editor")]
mod recovery;
mod rename;
mod runtime;
mod snapshot;
mod verification;
use serde_json::{Value, json};
use std::{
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
    let mut documents = documents::Documents::new();
    #[cfg(feature = "editor")]
    let mut recovery = recovery::Index::new()?;
    let mut shutdown = false;
    let mut encoding = Encoding::Utf16;
    let mut transactional = false;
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
                    let edits = &params["capabilities"]["workspace"]["workspaceEdit"];
                    transactional = edits["documentChanges"] == true
                        && matches!(
                            edits["failureHandling"].as_str(),
                            Some("transactional" | "textOnlyTransactional")
                        );
                    send(
                        output,
                        json!({"jsonrpc":"2.0","id":id,"result":{"capabilities":{"experimental":{"giltVerify":true},"positionEncoding":encoding,"textDocumentSync":{"openClose":true,"change":1},"workspace":{"workspaceFolders":{"supported":true,"changeNotifications":true},"fileOperations":{"didRename":{"filters":[{"scheme":"file","pattern":{"glob":"**/*.{gilt,proof,json}"}}]}}},"documentFormattingProvider":true,"documentSymbolProvider":true,"hoverProvider":true,"semanticTokensProvider":{"legend":{"tokenTypes":["type"],"tokenModifiers":[]},"full":true},"definitionProvider":true,"referencesProvider":true,"renameProvider":{"prepareProvider":true},"completionProvider":{}},"serverInfo":{"name":"gilt","version":env!("CARGO_PKG_VERSION")}}}),
                    )?;
                }
            }
            "gilt/verify" => {
                if let Some(id) = id {
                    proofs.start(scope, output, id, params, &documents, encoding)?;
                }
            }
            "$/cancelRequest" => {
                proofs.cancel(output, Some(&params["id"]))?;
            }
            "workspace/didChangeWatchedFiles"
            | "workspace/didChangeConfiguration"
            | "workspace/didChangeWorkspaceFolders" => {
                proofs.workspace_changed(output, method, params)?;
            }
            "shutdown" => {
                proofs.cancel(output, None)?;
                shutdown = true;
                if let Some(id) = id {
                    send(output, json!({"jsonrpc":"2.0","id":id,"result":null}))?;
                }
            }
            "textDocument/didOpen"
            | "textDocument/didChange"
            | "workspace/didRenameFiles"
            | "textDocument/didClose" => lifecycle::update(
                output,
                method,
                params,
                &mut documents,
                &mut proofs,
                encoding,
                #[cfg(feature = "editor")]
                &mut recovery,
            )?,
            "textDocument/documentSymbol"
            | "textDocument/formatting"
            | "textDocument/hover"
            | "textDocument/semanticTokens/full"
            | "textDocument/definition"
            | "textDocument/references"
            | "textDocument/prepareRename"
            | "textDocument/rename"
            | "textDocument/completion" => {
                if id.is_some() {
                    navigation::respond(
                        output,
                        &message,
                        method,
                        &documents,
                        encoding,
                        transactional,
                        #[cfg(feature = "editor")]
                        &recovery,
                    )?;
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
