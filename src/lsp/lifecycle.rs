use super::{
    Encoding,
    documents::{Document, Documents, by_path, file_path},
    imports, runtime, send, syntax,
    verification::Proofs,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    io::{self, Write},
    sync::Mutex,
};

fn publish(
    output: &Mutex<impl Write>,
    uri: &str,
    document: &Document,
    signatures: imports::Signatures,
    encoding: Encoding,
) -> io::Result<()> {
    let Document {
        version,
        text: source,
    } = document;
    let error = if runtime::is_program(source) {
        crate::runtime::emit(source).err()
    } else {
        syntax::parse(source)
            .and_then(|mut program| signatures.validate(&mut program))
            .err()
    };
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

pub(super) fn update(
    output: &Mutex<impl Write>,
    method: &str,
    params: &Value,
    documents: &mut Documents,
    proofs: &mut Proofs,
    encoding: Encoding,
    #[cfg(feature = "editor")] recovery: &mut super::recovery::Index,
) -> io::Result<()> {
    let mut changed = Vec::new();
    match method {
        "textDocument/didOpen" | "textDocument/didChange" => {
            let document = &params["textDocument"];
            let Some(uri) = document["uri"].as_str() else {
                return Ok(());
            };
            let Some(version) = document["version"].as_i64() else {
                return Ok(());
            };
            if documents.get(uri).is_some_and(|old| version <= old.version) {
                return Ok(());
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
                recovery.update(uri, documents.get(uri).map(|doc| doc.text.as_str()), text);
                documents.insert(
                    uri.into(),
                    Document {
                        version,
                        text: text.into(),
                    },
                );
                changed.push(uri);
            }
        }
        "workspace/didRenameFiles" => {
            for file in params["files"].as_array().into_iter().flatten() {
                for uri in [&file["oldUri"], &file["newUri"]]
                    .into_iter()
                    .filter_map(Value::as_str)
                {
                    proofs.invalidate(output, uri)?;
                    changed.push(uri);
                }
                if let (Some(old), Some(new)) = (file["oldUri"].as_str(), file["newUri"].as_str())
                    && let Some(document) = documents.remove(old)
                {
                    #[cfg(feature = "editor")]
                    recovery.close(old);
                    if !documents.contains_key(new) {
                        #[cfg(feature = "editor")]
                        recovery.update(new, None, &document.text);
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
                changed.push(uri);
                #[cfg(feature = "editor")]
                recovery.close(uri);
                send(
                    output,
                    json!({"jsonrpc":"2.0","method":"textDocument/publishDiagnostics","params":{"uri":uri,"diagnostics":[]}}),
                )?;
            }
        }
        _ => unreachable!(),
    }
    let open = by_path(documents).unwrap_or_default();
    let mut affected = BTreeSet::new();
    for uri in changed {
        affected.insert(uri);
        if let Some(path) = file_path(uri) {
            affected.extend(imports::affected(&path, &open));
        }
    }
    for uri in affected {
        let Some(doc) = documents.get(uri) else {
            continue;
        };
        if file_path(uri).is_some_and(|p| p.extension().is_some_and(|ext| ext == "json")) {
            continue;
        }
        let signatures = imports::signatures(
            uri,
            &open,
            #[cfg(feature = "editor")]
            recovery,
        );
        publish(output, uri, doc, signatures.unwrap_or_default(), encoding)?;
    }
    Ok(())
}
