use super::{Encoding, Value, json, syntax};
use syntax::Token;

pub(super) fn is_program(source: &str) -> bool {
    source
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("//"))
        .and_then(|line| line.strip_prefix("program"))
        .is_some_and(|rest| {
            rest.is_empty() || rest.starts_with(['{', '/']) || rest.starts_with(char::is_whitespace)
        })
}

fn hover(name: &str, detail: &str) -> Value {
    let value = format!("{name}: {detail}\ngilt runtime dialect, no proof run");
    json!({"contents":{"kind":"plaintext","value":value}})
}

fn detail(tokens: &[Token], i: usize) -> Option<String> {
    let next = tokens.get(i + 2)?.text;
    Some(match tokens[i - 1].text {
        "bytes" => format!("u8[{next}] owner"),
        "slice" => format!("exclusive borrow of {next}"),
        "shared" => format!("shared borrow of {next}"),
        ">" if i >= 4 => format!("{}<{}> owner", tokens[i - 4].text, tokens[i - 2].text),
        "as" => "read-only snapshot".into(),
        _ if tokens[i + 1].text == "[" => format!("u64[{next}]"),
        _ => "u64".into(),
    })
}

enum Binding {
    Local,
    Block,
    Index,
}

fn declaration(tokens: &[Token], i: usize) -> Option<Binding> {
    let prev = tokens[i - 1].text;
    let next = tokens[i + 1].text;
    match (prev, next) {
        ("let", "=" | "[") | ("bytes", "[") => Some(Binding::Local),
        ("slice", "=") | ("as", "{") => Some(Binding::Block),
        ("shared", "=") if i >= 2 && tokens[i - 2].text == "slice" => Some(Binding::Block),
        (">", "[")
            if i >= 4
                && tokens[i - 3].text == "<"
                && matches!(tokens[i - 4].text, "list" | "map") =>
        {
            Some(Binding::Block)
        }
        ("forall", "<") if i >= 2 && tokens[i - 2].text == "invariant" => Some(Binding::Index),
        _ => None,
    }
}

pub(super) fn request(
    method: &str,
    document: &super::documents::Document,
    params: &Value,
    encoding: Encoding,
) -> Option<Value> {
    let source = document.text.as_str();
    let pos = encoding.offset(source, &params["position"])?;
    let tokens = syntax::tokenize(source, false, true).ok()?;
    let selected = tokens
        .iter()
        .find(|t| t.start <= pos && pos < t.start + t.text.len())?;
    if selected == &tokens[0] && method == "textDocument/hover" {
        return Some(hover("program", "imperative program"));
    }
    if !selected
        .text
        .starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
    {
        return None;
    }
    let mut scopes = Vec::new();
    let mut active = None;
    let mut pending = None;
    let mut index = None;
    let mut sites = Vec::new();
    let mut walk = tokens.iter().enumerate();
    while let Some((i, token)) = walk.next() {
        match token.text {
            "record" | "enum"
                if scopes.len() == 1
                    && matches!(tokens[i - 1].text, "{" | "}" | ";")
                    && tokens.get(i + 2).is_some_and(|t| t.text == "{") =>
            {
                walk.find(|(_, t)| t.text == "}")?;
            }
            "{" => {
                scopes.push(active);
                if let Some((i, Binding::Block)) = pending.take() {
                    active = Some(i);
                }
            }
            "}" => {
                pending = None;
                active = scopes.pop()?;
            }
            ":" => {
                if let Some((i, Binding::Index)) = pending.take() {
                    index = Some(i);
                }
            }
            ";" => {
                index = None;
                if let Some((i, Binding::Local)) = pending.take() {
                    active = Some(i);
                }
            }
            name if name == selected.text && i > 0 => {
                let prev = tokens[i - 1].text;
                let next = tokens[i + 1].text;
                if next == "("
                    || (next == "." && tokens.get(i + 3).is_some_and(|t| t.text == "("))
                    || matches!(prev, "." | "by")
                    || (prev == "<" && i >= 2 && matches!(tokens[i - 2].text, "list" | "map"))
                    || (next == "{" && tokens.get(i + 3).is_some_and(|t| t.text == ":"))
                    || (next == ":" && matches!(prev, "{" | ","))
                    || (prev == "slice" && name == "shared" && next != "=")
                {
                    continue;
                }
                if let Some(kind) = declaration(&tokens, i) {
                    pending = Some((i, kind));
                    sites.push((token.start, i));
                } else if let Some(declaration) = index.or(active) {
                    sites.push((token.start, declaration));
                }
            }
            _ => {}
        }
    }
    let &(_, declaration) = sites.iter().find(|(start, _)| *start == selected.start)?;
    let location = |start: usize| {
        json!({"uri":params["textDocument"]["uri"],
        "range":{"start":encoding.position(source,start),"end":encoding.position(source,start+selected.text.len())}})
    };
    match method {
        "textDocument/prepareRename" | "textDocument/rename" => {
            if matches!(selected.text, "invariant" | "forall" | "decreases") {
                return None;
            }
            let uri = params["textDocument"]["uri"].as_str()?;
            crate::runtime::emit(source).ok()?;
            let mut range = super::ranges(source, encoding, selected.text.len());
            if method == "textDocument/prepareRename" {
                return Some(range(selected.start));
            }
            let new = params["newName"].as_str()?;
            if !new.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                || !new.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                || crate::runtime::reserved_variable(new)
                || matches!(new, "_" | "shared" | "invariant" | "forall" | "decreases")
            {
                return None;
            }
            let starts: Vec<_> = sites
                .into_iter()
                .filter_map(|(start, binding)| (binding == declaration).then_some(start))
                .collect();
            let candidate = super::rename::candidate(source, &starts, selected.text.len(), new)?;
            crate::runtime::emit(&candidate).ok()?;
            let change =
                super::rename::change(uri, document, starts, selected.text.len(), new, encoding);
            Some(json!({"documentChanges":[change]}))
        }
        "textDocument/hover" => Some(hover(selected.text, &detail(&tokens, declaration)?)),
        "textDocument/definition" => Some(location(tokens[declaration].start)),
        "textDocument/references" => {
            let include = params["context"]["includeDeclaration"] == true;
            Some(Value::Array(
                sites
                    .into_iter()
                    .filter(|&(start, binding)| {
                        binding == declaration && (include || start != tokens[declaration].start)
                    })
                    .map(|(start, _)| location(start))
                    .collect(),
            ))
        }
        _ => None,
    }
}
