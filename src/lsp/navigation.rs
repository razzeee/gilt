#[cfg(feature = "editor")]
use super::recovery;
use super::{
    Encoding, bindings,
    documents::{Document, Documents, Open, by_path},
    imports, ranges, rename, runtime, send, syntax,
};
use serde_json::{Value, json};
use std::{
    io::{self, Write},
    sync::Mutex,
};

pub(super) fn function_hover(source: &str, function: &syntax::Function) -> String {
    let mut value = source[function.span.start..function.header_end].to_owned();
    if let Ok(docs) = crate::comments::collect(source)
        && let Some(lines) = docs.declarations.get(&function.span.start)
    {
        value.push('\n');
        for line in lines {
            value.push('\n');
            value.push_str(line[3..].trim_start());
        }
    }
    value
}

pub(super) fn symbols(program: &syntax::Program, source: &str, encoding: Encoding) -> Vec<Value> {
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

fn function_request(
    method: &str,
    document: &Document,
    open: &Open,
    workspace: Option<&imports::Workspace>,
    params: &Value,
    encoding: Encoding,
    #[cfg(feature = "editor")] recovery: &recovery::Index,
) -> Option<Value> {
    let source = document.text.as_str();
    let uri = params["textDocument"]["uri"].as_str()?;
    #[cfg(feature = "editor")]
    let recovered;
    let parse = |text: &str| match method {
        "textDocument/hover" | "textDocument/semanticTokens/full" => {
            syntax::parse_with_scalars(text)
        }
        _ => syntax::parse(text).map(|p| (p, Default::default())),
    };
    let ((mut program, scalars), input) = match parse(source) {
        Ok(program) => (program, source),
        #[cfg(feature = "editor")]
        Err(_)
            if matches!(
                method,
                "textDocument/definition"
                    | "textDocument/hover"
                    | "textDocument/semanticTokens/full"
                    | "textDocument/references"
                    | "textDocument/documentSymbol"
            ) =>
        {
            recovered = recovery.recover(uri, source)?;
            (parse(&recovered).ok()?, recovered.as_str())
        }
        Err(_) => return None,
    };
    if method == "textDocument/semanticTokens/full" {
        let mut data = Vec::with_capacity(scalars.len() * 5);
        let mut previous = 0;
        for (start, (_, length)) in scalars {
            let gap = &source[previous..start];
            let lines = gap.matches('\n').count();
            let column: usize = gap
                .rsplit('\n')
                .next()?
                .chars()
                .map(|c| encoding.width(c))
                .sum();
            data.extend([lines, column, length, 0, 0]);
            previous = start;
        }
        return Some(json!({"data":data}));
    }
    if method == "textDocument/documentSymbol" {
        return Some(Value::Array(symbols(&program, source, encoding)));
    }
    if method == "textDocument/completion" {
        return Some(Value::Array(program.functions.iter().map(|f|
            json!({"label":f.name,"kind":3,"detail":&source[f.span.start..f.header_end]})
        ).collect()));
    }
    let signatures = imports::signatures(uri, workspace).unwrap_or_default();
    let validation = signatures.validate(&mut program);
    if method != "textDocument/hover" {
        validation.as_ref().ok()?;
    }
    let pos = encoding.offset(source, &params["position"])?;
    let tokens = syntax::tokenize(input, false, false).ok()?;
    let token = tokens
        .iter()
        .find(|t| t.start <= pos && pos < t.start + t.text.len())?;
    let name = token.text;
    if method == "textDocument/hover"
        && let Some(&(scalar, _)) = scalars.get(&token.start)
    {
        let canonical = program.type_name(scalar);
        let mut value = if name == canonical {
            canonical
        } else {
            format!("{name}: {canonical}")
        };
        if scalar == syntax::Type::F32 {
            value.push_str(" (IEEE 754 binary32)");
        } else if scalar == syntax::Type::F64 {
            value.push_str(" (IEEE 754 binary64)");
        } else if scalar == syntax::Type::String {
            value.push_str(" (immutable Unicode text)");
        } else if let Some(scalar) = scalar.scalar() {
            match scalar {
                syntax::Scalar::U8 => value.push_str(" (0 through 255)"),
                syntax::Scalar::U16 => value.push_str(" (0 through 65535)"),
                syntax::Scalar::I8 => value.push_str(" (-128 through 127)"),
                syntax::Scalar::I16 => value.push_str(" (-32768 through 32767)"),
                syntax::Scalar::I32 => value.push_str(" (-2147483648 through 2147483647)"),
                syntax::Scalar::I64 => {
                    value.push_str(" (-9223372036854775808 through 9223372036854775807)")
                }
                syntax::Scalar::U32 => value.push_str(" (0 through 4294967295)"),
                syntax::Scalar::U64 => value.push_str(" (0 through 18446744073709551615)"),
                syntax::Scalar::Bool => value.push_str(" (false or true)"),
            }
        }
        return Some(json!({"contents":{"kind":"plaintext","value":value},
            "range":ranges(source, encoding, name.len())(token.start)}));
    }
    let binding = bindings::resolve(&program, &tokens, *token)?;
    if binding.local_type.is_none()
        && matches!(method, "textDocument/prepareRename" | "textDocument/rename")
    {
        imports::standalone_rename(uri, open)?;
    }
    if method == "textDocument/hover" {
        let value = if let Some(ty) = binding.local_type {
            validation.ok()?;
            format!("{name}: {}", program.type_name(ty))
        } else {
            let function = program
                .functions
                .iter()
                .find(|f| f.name_start == binding.sites[0])?;
            function_hover(source, function)
        };
        return Some(json!({"contents":{"kind":"plaintext","value":value}}));
    }
    let mut sites = binding.sites;
    let declaration = sites[0];
    if method == "textDocument/definition" {
        return Some(
            json!({"uri":uri,"range":{"start":encoding.position(source,declaration),"end":encoding.position(source,declaration+name.len())}}),
        );
    }
    sites.sort_unstable();
    let mut range = ranges(source, encoding, name.len());
    match method {
        "textDocument/prepareRename" => Some(range(token.start)),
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
            if program
                .enums
                .iter()
                .any(|d| d.variants.iter().any(|v| v.name == new))
            {
                return None;
            }
            if binding.local_type.is_some()
                && matches!(new, "decreases" | "Option" | "Result" | "_")
            {
                return None;
            }
            let candidate = rename::replace(source, &sites, name, new)?;
            signatures
                .validate(&mut syntax::parse(&candidate).ok()?)
                .ok()?;
            let mut change = rename::change(uri, document, sites, name.len(), new, encoding);
            if binding.local_type.is_some() {
                Some(json!({"documentChanges":[change]}))
            } else {
                Some(json!({"changes":{(uri):change["edits"].take()}}))
            }
        }
        _ => None,
    }
}

pub(super) fn respond(
    output: &Mutex<impl Write>,
    message: &Value,
    method: &str,
    documents: &Documents,
    encoding: Encoding,
    transactional: bool,
    #[cfg(feature = "editor")] recovery: &recovery::Index,
) -> io::Result<()> {
    let id = &message["id"];
    let params = &message["params"];
    let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
    let open = by_path(documents);
    let duplicate = open.is_none();
    let open = open.unwrap_or_default();
    let workspace = match imports::Workspace::for_uri(
        uri,
        &open,
        #[cfg(feature = "editor")]
        recovery,
    ) {
        Ok(workspace) => workspace,
        Err(message) => {
            return send(
                output,
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32602,"message":message}}),
            );
        }
    };
    if matches!(method, "textDocument/prepareRename" | "textDocument/rename")
        && documents.contains_key(uri)
        && (duplicate || rename::editable(uri, &open).is_none())
    {
        return send(output, json!({"jsonrpc":"2.0","id":id,"result":null}));
    }
    let result = match documents.get(uri) {
        Some(document)
            if runtime::is_program(&document.text)
                && matches!(
                    method,
                    "textDocument/hover"
                        | "textDocument/definition"
                        | "textDocument/references"
                        | "textDocument/prepareRename"
                        | "textDocument/rename"
                ) =>
        {
            let result = runtime::request(method, document, params, encoding);
            json!({"jsonrpc":"2.0","id":id,"result":result})
        }
        Some(document) if method != "textDocument/formatting" => {
            let result = imports::navigate(
                method,
                params,
                encoding,
                &open,
                transactional,
                workspace.as_ref(),
            );
            if method == "textDocument/rename"
                && result
                    .as_ref()
                    .is_some_and(|r| r["documentChanges"].is_array())
            {
                send(
                    output,
                    json!({"jsonrpc":"2.0","method":"window/showMessage","params":{"type":2,"message":"Review contracts and trusted examples before applying this rename. Trusted files will stay unchanged."}}),
                )?;
            }
            let result = result.or_else(|| {
                function_request(
                    method,
                    document,
                    &open,
                    workspace.as_ref(),
                    params,
                    encoding,
                    #[cfg(feature = "editor")]
                    recovery,
                )
            });
            json!({"jsonrpc":"2.0","id":id,"result":result})
        }
        Some(Document { text: source, .. }) => match syntax::format(source) {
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
    send(output, result)
}
