#[cfg(test)]
use super::position;
use super::{io, syntax};
use std::collections::BTreeMap;
use tree_sitter::{InputEdit, Parser, Point, Tree};

unsafe extern "C" {
    fn tree_sitter_gilt() -> *const ();
}

pub(super) struct Index {
    parser: Parser,
    trees: BTreeMap<String, Tree>,
}

fn point(source: &str, byte: usize) -> Point {
    let prefix = &source[..byte];
    Point::new(
        prefix.matches('\n').count(),
        prefix.rsplit('\n').next().unwrap().len(),
    )
}

fn edit(old: &str, new: &str) -> InputEdit {
    let shared = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    let start = old.floor_char_boundary(shared);
    let suffix = old[start..]
        .bytes()
        .rev()
        .zip(new[start..].bytes().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let old_end = old.ceil_char_boundary(old.len() - suffix);
    let new_end = new.len() - (old.len() - old_end);
    InputEdit {
        start_byte: start,
        old_end_byte: old_end,
        new_end_byte: new_end,
        start_position: point(old, start),
        old_end_position: point(old, old_end),
        new_end_position: point(new, new_end),
    }
}

impl Index {
    pub(super) fn new() -> io::Result<Self> {
        let mut parser = Parser::new();
        let language = unsafe { tree_sitter_language::LanguageFn::from_raw(tree_sitter_gilt) };
        parser
            .set_language(&language.into())
            .map_err(io::Error::other)?;
        Ok(Self {
            parser,
            trees: BTreeMap::new(),
        })
    }

    pub(super) fn update(&mut self, uri: &str, old: Option<&str>, source: &str) {
        if let Some(path) = super::documents::file_path(uri)
            && crate::validate_source_path(&path).is_err()
        {
            return;
        }
        let mut tree = self.trees.remove(uri);
        if let (Some(tree), Some(old)) = (&mut tree, old) {
            tree.edit(&edit(old, source));
        }
        if let Some(tree) = self.parser.parse(source, tree.as_ref()) {
            self.trees.insert(uri.to_owned(), tree);
        }
    }

    pub(super) fn close(&mut self, uri: &str) {
        self.trees.remove(uri);
    }

    pub(super) fn recover(&self, uri: &str, source: &str) -> Option<String> {
        let root = self.trees.get(uri)?.root_node();
        let mut cursor = root.walk();
        let mut recovered: Vec<_> = source
            .bytes()
            .map(|b| if b == b'\n' { b } else { b' ' })
            .collect();
        for node in root.named_children(&mut cursor) {
            let range = node.byte_range();
            if node.has_error() {
                recover_declarations(&source[range.clone()], &mut recovered[range]);
            } else if matches!(node.kind(), "function_definition" | "test_definition") {
                recovered[range.clone()].copy_from_slice(&source.as_bytes()[range]);
            }
        }
        String::from_utf8(recovered).ok()
    }

    #[cfg(test)]
    fn symbols(&self, uri: &str, source: &str) -> Option<Vec<super::Value>> {
        let program = syntax::parse(&self.recover(uri, source)?).ok()?;
        Some(super::navigation::symbols(
            &program,
            source,
            super::Encoding::Utf16,
        ))
    }
}

fn recover_declarations(mut text: &str, mut output: &mut [u8]) {
    while !text.is_empty() {
        let (tokens, next) = match syntax::tokenize(text, false, false) {
            Ok(tokens) => (tokens, text.len()),
            Err(error) => {
                let prefix = &text[..error.start];
                let Ok(tokens) = syntax::tokenize(prefix, false, false) else {
                    break;
                };
                (tokens, text.ceil_char_boundary(error.end))
            }
        };
        let mut start = None;
        for token in tokens {
            if matches!(token.text, "fn" | "test" | "") {
                if let Some(begin) = start {
                    let range = begin..token.start;
                    if syntax::parse(&text[range.clone()]).is_ok() {
                        output[range.clone()].copy_from_slice(&text.as_bytes()[range]);
                    }
                }
                start = Some(token.start);
            }
        }
        text = &text[next..];
        output = &mut output[next..];
    }
}

#[test]
fn tail_measure_survives_an_edit() {
    let mut index = Index::new().unwrap();
    let source = include_str!("../../examples/tail.gilt");
    let broken = source.replace("decreases n;", "decreases ;");
    index.update("file", None, &broken);
    index.update("file", Some(&broken), source);
    let symbols = index.symbols("file", source).unwrap();
    assert_eq!(symbols[0]["name"], "swap");
    assert!(
        symbols[0]["detail"]
            .as_str()
            .unwrap()
            .ends_with("decreases n;")
    );
}

#[test]
fn union_signatures_and_matches_preserve_symbols() {
    let mut index = Index::new().unwrap();
    let source = include_str!("../../examples/unions.gilt");
    index.update("file", None, source);
    let symbols = index.symbols("file", source).unwrap();
    assert_eq!(symbols.len(), 2);
    assert_eq!(symbols[0]["name"], "successor");
    assert_eq!(symbols[1]["name"], "quotient");
}

#[test]
fn incomplete_contract_preserves_neighbors_across_edits() {
    let mut index = Index::new().unwrap();
    let source = include_str!("../../examples/transfer.gilt");
    let broken = source.replacen("else { sender });", "else { sender })", 1);
    assert!(crate::syntax::parse(&broken).is_err());
    index.update("file", None, source);
    let initial = index.symbols("file", source).unwrap();
    let program = crate::syntax::parse(source).unwrap();
    assert_eq!(initial.len(), program.functions.len());
    for (symbol, f) in initial.iter().zip(program.functions) {
        assert_eq!(symbol["name"], f.name);
        assert_eq!(symbol["range"]["start"], position(source, f.span.start));
        assert_eq!(symbol["range"]["end"], position(source, f.span.end));
        assert_eq!(
            symbol["selectionRange"]["start"],
            position(source, f.name_start)
        );
    }
    index.update("file", Some(source), &broken);
    let recovered = index.symbols("file", &broken).unwrap();
    assert_eq!(
        recovered
            .iter()
            .map(|s| s["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["can_transfer", "credit", "transfer_laws"]
    );
    assert_eq!(
        recovered[1]["range"]["start"],
        position(&broken, broken.find("fn credit").unwrap())
    );
    index.update("file", Some(&broken), source);
    assert_eq!(index.symbols("file", source).unwrap(), initial);
}
