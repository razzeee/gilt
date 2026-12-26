use super::{BTreeMap, Value, io, json, position};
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

    pub(super) fn symbols(&self, uri: &str, source: &str) -> Option<Vec<Value>> {
        let root = self.trees.get(uri)?.root_node();
        let mut cursor = root.walk();
        Some(root.named_children(&mut cursor).filter_map(|node| {
            if node.kind() != "function_definition" || node.has_error() {
                return None;
            }
            let name = node.child_by_field_name("name")?;
            let body = node.child_by_field_name("body")?;
            Some(json!({
                "kind": 12, "name": source[name.byte_range()],
                "detail": source[name.end_byte()..body.start_byte()].trim_end(),
                "range": {"start": position(source, node.start_byte()), "end": position(source, node.end_byte())},
                "selectionRange": {"start": position(source, name.start_byte()), "end": position(source, name.end_byte())}
            }))
        }).collect())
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
    let source = include_str!("../../examples/transfer.proof");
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
