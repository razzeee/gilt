use super::{Value, json, request};

const URI: &str = "file:///loop.gilt";

#[test]
fn legacy_runtime_path_blocks_borrow_diagnostics_and_hover() {
    let uri = "file:///packet.proof";
    let source =
        "program { bytes data[2]; slice shared h = data[0,1] { data[0] = 2; print(h[0]); } }";
    let messages = super::responses([
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}),
        json!({"id":1,"method":"textDocument/hover","params":{"textDocument":{"uri":uri},"position":{"line":0,"character":16}}}),
    ]);
    super::assert_rename(
        &messages[0]["params"]["diagnostics"][0]["message"],
        "/packet.proof",
    );
    super::assert_rename(&messages[1]["error"]["message"], "/packet.proof");
}

#[test]
fn runtime_diagnostic_after_a_non_bmp_character_uses_utf16_columns() {
    let source = "program { print(\"📦\"); ☃ }";
    let error = gilt::runtime::emit(source).unwrap_err();
    assert_eq!(&source[error.start..error.end], "☃");
    let messages = super::responses([
        json!({"method":"initialize","id":0}),
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":URI,"version":1,"text":source}}}),
    ]);
    let diagnostic = &messages.last().unwrap()["params"]["diagnostics"][0];
    assert_eq!(diagnostic["data"], json!(error));
    assert_eq!(diagnostic["range"], location(0, 23, 1)["range"]);
}

#[test]
fn live_borrow_marks_the_same_owner_in_the_compiler_and_editor() {
    let source = "program { bytes data[2]; slice shared h = data[0,1] { // café 📦\n  data[0] = 2; print(h[0]); } }";
    let start = source.find("data[0] =").unwrap();
    let later = source.find("h[0]").unwrap();
    let borrow = source.find("slice").unwrap();
    let error = gilt::runtime::emit(source).unwrap_err();
    assert_eq!((error.start, error.end), (start, start + 4));
    assert_eq!(
        error.message,
        format!(
            "cannot write to `data`: shared slice `h` borrowed at byte {borrow} is used again at byte {later}"
        )
    );
    let uri = "file:///packet.gilt";
    let messages = super::responses([
        json!({"method":"initialize","id":0}),
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}),
    ]);
    let diagnostic = &messages.last().unwrap()["params"]["diagnostics"][0];
    assert_eq!(diagnostic["data"], json!(error));
    assert_eq!(diagnostic["range"], location(1, 2, 4)["range"]);
}

fn navigate(source: &str, queries: &[(&str, usize, usize)]) -> Vec<Value> {
    let mut messages = vec![
        json!({"method":"initialize","id":0}),
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":URI,"version":1,"text":source}}}),
    ];
    for (id, (method, line, character)) in queries.iter().enumerate() {
        messages.push(json!({"method":format!("textDocument/{method}"),"id":id+1,
            "params":{"textDocument":{"uri":URI},"position":{"line":line,"character":character},
            "context":{"includeDeclaration":false}}}));
    }
    request(messages)
}

fn location(line: usize, column: usize, length: usize) -> Value {
    json!({"uri":URI,"range":{"start":{"line":line,"character":column},
        "end":{"line":line,"character":column+length}}})
}

fn rename(source: &str, line: usize, character: usize, new: &str) -> Vec<Value> {
    let params = json!({"textDocument":{"uri":URI},"position":{"line":line,"character":character}});
    request([
        json!({"method":"initialize","id":0}),
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":URI,"version":7,"text":source}}}),
        json!({"method":"textDocument/prepareRename","id":1,"params":params}),
        json!({"method":"textDocument/rename","id":2,"params":{"newName":new,"textDocument":params["textDocument"],"position":params["position"]}}),
    ])
}

#[test]
fn rename_only_changes_the_selected_borrow_in_nested_blocks() {
    let source = r#"program {
  bytes data[8];
  slice shared s = data[0,2] {
    if 1 { print(s[0]); write("s"); } // s
  }
  slice s = data[2,2] { s[1] = 0; }
}"#;
    let results = rename(source, 3, 17, "part");
    assert_eq!(results[1], location(3, 17, 1)["range"]);
    let change = &results[2]["documentChanges"][0];
    assert_eq!(change["textDocument"], json!({"uri":URI,"version":7}));
    let mut edited = source.to_owned();
    for edit in change["edits"].as_array().unwrap().iter().rev() {
        let offset = |end: &str| {
            let pos = &edit["range"][end];
            source
                .split_inclusive('\n')
                .take(pos["line"].as_u64().unwrap() as usize)
                .map(str::len)
                .sum::<usize>()
                + pos["character"].as_u64().unwrap() as usize
        };
        edited.replace_range(
            offset("start")..offset("end"),
            edit["newText"].as_str().unwrap(),
        );
    }
    assert_eq!(
        edited,
        r#"program {
  bytes data[8];
  slice shared part = data[0,2] {
    if 1 { print(part[0]); write("s"); } // s
  }
  slice s = data[2,2] { s[1] = 0; }
}"#
    );
    gilt::runtime::emit(&edited).unwrap();
}

#[test]
fn local_rename_preserves_collection_fields() {
    let source = "program {
let count = 1;
record Item { count: u8 }
budget(2);
list<Item> stock[1] {
append(stock, Item { count: count }) {} else { return; }
write_lists(stock);
map<Item> index[1] by count { print(stock[0].count); }
}
}";
    let edits = rename(source, 1, 4, "quantity");
    assert_eq!(
        edits[2]["documentChanges"][0]["edits"],
        json!([
            {"range":location(1,4,5)["range"],"newText":"quantity"},
            {"range":location(5,28,5)["range"],"newText":"quantity"}
        ])
    );
    assert!(rename(source, 2, 14, "quantity")[1].is_null());
}

#[test]
fn local_rename_preserves_record_field_types() {
    let source = "program {
let u8 = 1;
record Item { count: u8 }
budget(8);
list<Item> rows[1] {
append(rows, Item { count: u8 }) {} else { return; }
write_lists(rows);
}
}";
    let edits = rename(source, 1, 4, "u64");
    assert_eq!(
        edits[2]["documentChanges"][0]["edits"],
        json!([
            {"range":location(1,4,2)["range"],"newText":"u64"},
            {"range":location(5,27,2)["range"],"newText":"u64"}
        ])
    );
    assert!(rename(source, 2, 21, "u64")[1].is_null());
}

#[test]
fn local_rename_preserves_type_names_in_declarations_and_constructors() {
    let source = "program {
let Item = 1;
record Item { count: u64 }
enum Choice { One(Item) }
let value = Item { count: Item };
if Item { print(Item); }
}";
    let edits = rename(source, 1, 4, "amount");
    assert_eq!(
        edits[2]["documentChanges"][0]["edits"],
        json!([
            {"range":location(1,4,4)["range"],"newText":"amount"},
            {"range":location(4,26,4)["range"],"newText":"amount"},
            {"range":location(5,3,4)["range"],"newText":"amount"},
            {"range":location(5,16,4)["range"],"newText":"amount"}
        ])
    );
}

#[test]
fn collection_owners_and_snapshot_receivers_resolve_in_their_blocks() {
    let source = "program {
record Item { count: u8 }
budget(2);
list<Item> rows[1] { write_lists(rows); }
map<Item> stock[1] by count {
lookup(stock,1) as item { print(item.count); } else {}
lookup(stock,2) as item { print(item.count); } else {}
}
}";
    let results = navigate(
        source,
        &[
            ("definition", 3, 33),
            ("definition", 5, 7),
            ("definition", 5, 32),
            ("references", 6, 19),
        ],
    );
    assert_eq!(results[1], location(3, 11, 4));
    assert_eq!(results[2], location(4, 10, 5));
    assert_eq!(results[3], location(5, 19, 4));
    assert_eq!(results[4], json!([location(6, 32, 4)]));
    assert_eq!(
        rename(source, 5, 32, "old")[2]["documentChanges"][0]["edits"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn runtime_rename_preserves_helper_calls() {
    let source = "program { fn a() { assert(1); } fn b() { assert(0); } let a = 1; a(); }";
    let local = source.find("a =").unwrap();
    let call = source.rfind("a()").unwrap();
    let results = rename(source, 0, local, "b");
    assert_eq!(
        results[2]["documentChanges"][0]["edits"],
        json!([{"range":location(0, local, 1)["range"],"newText":"b"}])
    );
    assert!(rename(source, 0, call, "b")[1].is_null());
}

#[test]
fn runtime_rename_rejects_capture_and_invalid_names() {
    let source = "program {
  bytes data[8];
  slice s = data[0,2] { s[1] = 0; }
  while 0 invariant forall k < 8: data[k] == 0; {}
}";
    for (line, column, new) in [
        (1, 8, "s"),
        (2, 8, "data"),
        (3, 27, "data"),
        (3, 27, "print"),
        (1, 8, "invariant"),
        (2, 8, "shared"),
        (2, 8, "s "),
        (2, 8, "0bad"),
        (2, 8, "_"),
    ] {
        let results = rename(source, line, column, new);
        assert!(results[1].is_object(), "{line}:{column}");
        assert!(results[2].is_null(), "{new}: {}", results[2]);
    }
}

#[test]
fn owner_and_scoped_borrows_have_distinct_references_and_hover() {
    let source = "// buffers\r\nprogram {
  bytes data[8];
  let a[2];
  slice shared s = data[0,2] {
    a[0] = s[0];
  }
  slice s = data[2,2] {
    s[1] = a[0];
  }
  print(data[1]);
}";
    let results = navigate(
        source,
        &[
            ("definition", 5, 11),
            ("definition", 8, 4),
            ("references", 2, 8),
            ("references", 5, 11),
            ("definition", 8, 11),
            ("hover", 1, 0),
            ("hover", 2, 8),
            ("hover", 5, 11),
            ("hover", 8, 4),
            ("hover", 8, 11),
        ],
    );
    assert_eq!(results[1], location(4, 15, 1));
    assert_eq!(results[2], location(7, 8, 1));
    assert_eq!(
        results[3],
        json!([location(4, 19, 4), location(7, 12, 4), location(10, 8, 4)])
    );
    assert_eq!(results[4], json!([location(5, 11, 1)]));
    assert_eq!(results[5], location(3, 6, 1));
    for (hover, detail) in results[6..].iter().zip([
        "program",
        "owner",
        "shared borrow of data",
        "exclusive borrow of data",
        "u64[2]",
    ]) {
        let text = hover["contents"]["value"].as_str().unwrap();
        assert!(
            text.contains("runtime") && text.contains("no proof") && text.contains(detail),
            "{text}"
        );
    }
    let messages = super::responses([
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":URI,"version":1,"text":source}}}),
    ]);
    assert_eq!(messages[0]["params"]["diagnostics"], json!([]));
}

#[test]
fn loop_index_is_local_to_its_invariant() {
    let source = "program {
  let a[4];
  while 0
    invariant forall k < 4: a[k] == 0;
  {
    let k = 1;
    print(k);
  }
}";
    let results = navigate(
        source,
        &[
            ("definition", 3, 30),
            ("references", 3, 21),
            ("definition", 6, 10),
        ],
    );
    assert_eq!(results[1], location(3, 21, 1));
    assert_eq!(results[2], json!([location(3, 30, 1)]));
    assert_eq!(results[3], location(5, 8, 1));
}

#[test]
fn navigation_recovers_shadowed_names_until_the_loop_ends() {
    let source = "program {
  let i = 0;
  while i < 5 {
    while i < 2 {
      let i = i + 1;
      print(i);
    }
    i = i + 1;
  }
}";
    let results = navigate(
        source,
        &[
            ("definition", 5, 12),
            ("definition", 7, 4),
            ("references", 1, 6),
        ],
    );
    assert_eq!(results[1], location(4, 10, 1));
    assert_eq!(results[2], location(1, 6, 1));
    let messages = super::responses([
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":URI,"version":1,"text":source}}}),
    ]);
    assert_eq!(messages[0]["params"]["diagnostics"][0]["code"], "runtime");
    assert_eq!(
        results[3],
        json!([
            location(2, 8, 1),
            location(3, 10, 1),
            location(4, 14, 1),
            location(7, 4, 1),
            location(7, 8, 1)
        ])
    );
}
