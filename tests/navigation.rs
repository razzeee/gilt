use serde_json::{Value, json};

#[path = "navigation/imports.rs"]
mod imports;
#[path = "navigation/runtime.rs"]
mod runtime;

#[test]
fn integer_alias_hover_distinguishes_types_from_bindings() {
    let uri = "file:///length.gilt";
    let source = "fn size(x: uint8, byte: uint64, len: uint16) -> Result<byte, uint64> { Ok(x) }";
    let mut messages = vec![
        json!({"method":"initialize","id":0}),
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}),
    ];
    for (id, name) in ["uint8", "byte:", "byte,", "uint64>", "uint16"]
        .iter()
        .enumerate()
    {
        messages.push(json!({"method":"textDocument/hover","id":id+1,"params":{"textDocument":{"uri":uri},"position":{"line":0,"character":source.find(name).unwrap()+1}}}));
    }
    let results = request(messages);
    assert_eq!(results[1]["contents"]["value"], "uint8: u8 (0 through 255)");
    assert_eq!(results[2]["contents"]["value"], "byte: u64");
    assert_eq!(results[3]["contents"]["value"], "byte: u8 (0 through 255)");
    assert_eq!(
        results[4]["contents"]["value"],
        "uint64: u64 (0 through 18446744073709551615)"
    );
    assert_eq!(
        results[5]["contents"]["value"],
        "uint16: u16 (0 through 65535)"
    );
}

#[test]
fn type_spellings_remain_navigable_as_parameter_names() {
    let uri = "file:///echo.gilt";
    for (name, short, detail) in [
        ("uint16", "u16", "uint16: u16 (0 through 65535)"),
        ("uint32", "u32", "uint32: u32 (0 through 4294967295)"),
        ("int8", "i8", "int8: i8 (-128 through 127)"),
        ("int16", "i16", "int16: i16 (-32768 through 32767)"),
        (
            "int32",
            "i32",
            "int32: i32 (-2147483648 through 2147483647)",
        ),
        (
            "int64",
            "i64",
            "int64: i64 (-9223372036854775808 through 9223372036854775807)",
        ),
        ("float32", "f32", "float32: f32 (IEEE 754 binary32)"),
        ("float64", "f64", "float64: f64 (IEEE 754 binary64)"),
        ("string", "string", "string (immutable Unicode text)"),
    ] {
        let source = format!("fn echo({name}: {name}) -> {name} {{ {name} }}");
        let parameter = source.find(name).unwrap();
        let ty = source.find(": ").unwrap() + 2;
        let ret = source.find("-> ").unwrap() + 3;
        let body = source.rfind(name).unwrap();
        let range = |start: usize| json!({"start":{"line":0,"character":start},"end":{"line":0,"character":start+name.len()}});
        let results = request([
            json!({"method":"initialize","id":0}),
            json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}),
            json!({"method":"textDocument/hover","id":1,"params":{"textDocument":{"uri":uri},"position":{"line":0,"character":ty}}}),
            json!({"method":"textDocument/hover","id":2,"params":{"textDocument":{"uri":uri},"position":{"line":0,"character":body}}}),
            json!({"method":"textDocument/definition","id":3,"params":{"textDocument":{"uri":uri},"position":{"line":0,"character":body}}}),
            json!({"method":"textDocument/semanticTokens/full","id":4,"params":{"textDocument":{"uri":uri}}}),
            json!({"method":"textDocument/formatting","id":5,"params":{"textDocument":{"uri":uri}}}),
        ]);
        assert_eq!(results[1]["contents"]["value"], detail);
        assert_eq!(results[1]["range"], range(ty));
        assert_eq!(results[2]["contents"]["value"], format!("{name}: {short}"));
        assert_eq!(results[3]["range"], range(parameter));
        assert_eq!(
            results[4]["data"],
            json!([0, ty, name.len(), 0, 0, 0, ret - ty, name.len(), 0, 0])
        );
        let formatted = results[5][0]["newText"].as_str().unwrap();
        assert_eq!(
            formatted,
            format!("fn echo({name}: {short}) -> {short}\n{{\n    {name}\n}}\n")
        );
        assert_eq!(gilt::syntax::format(formatted).unwrap(), formatted);
    }
}

#[test]
fn type_errors_select_the_original_expression_after_alias_edits() {
    let uri = "file:///check.gilt";
    for (alias, short) in [
        ("uint32", "u32"),
        ("int16", "i16"),
        ("float32", "f32"),
        ("float64", "f64"),
        ("string", "string"),
    ] {
        let source = format!("fn check(x: u8, {alias}: {short}) -> bool {{ true }}");
        let edited = format!("fn check(x: uint8, {alias}: {alias}) -> bool {{ {alias} }}");
        let start = edited.rfind(alias).unwrap();
        let messages = responses([
            json!({"method":"initialize","id":0}),
            json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}),
            json!({"method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":edited}]}}),
        ]);
        let diagnostic = &messages.last().unwrap()["params"]["diagnostics"][0];
        assert_eq!(diagnostic["code"], "type");
        assert_eq!(
            diagnostic["message"],
            format!("expected `bool`, found `{short}`")
        );
        assert_eq!(
            diagnostic["range"],
            json!({"start":{"line":0,"character":start},"end":{"line":0,"character":start+alias.len()}})
        );
    }
}

#[test]
fn integer_alias_edits_shift_navigation_highlights_and_diagnostics() {
    let uri = "file:///length.gilt";
    let source = "fn size(x: u8, byte: u8) -> u8 { byte }";
    let edited = "fn size(x: uint8, byte: byte) -> u8 { byte }";
    let broken = edited.replace("{ byte }", "{ bytes }");
    let messages = responses([
        json!({"method":"initialize","id":0}),
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}),
        json!({"method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":edited}]}}),
        json!({"method":"textDocument/definition","id":1,"params":{"textDocument":{"uri":uri},"position":{"line":0,"character":39}}}),
        json!({"method":"textDocument/semanticTokens/full","id":2,"params":{"textDocument":{"uri":uri}}}),
        json!({"method":"textDocument/formatting","id":3,"params":{"textDocument":{"uri":uri}}}),
        json!({"method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":3},"contentChanges":[{"text":broken}]}}),
    ]);
    let result = |id: i32| &messages.iter().find(|m| m["id"] == id).unwrap()["result"];
    let range = |start: usize, end: usize| json!({"start":{"line":0,"character":start},"end":{"line":0,"character":end}});
    assert_eq!(result(1)["range"], range(18, 22));
    assert_eq!(
        result(3)[0]["newText"],
        gilt::syntax::format(source).unwrap()
    );
    let diagnostics = &messages.last().unwrap()["params"]["diagnostics"];
    assert_eq!(diagnostics[0]["range"], range(38, 43));
    assert_eq!(
        result(0)["capabilities"]["semanticTokensProvider"]["legend"]["tokenTypes"],
        json!(["type"])
    );
    assert_eq!(
        result(2)["data"],
        json!([0, 11, 5, 0, 0, 0, 13, 4, 0, 0, 0, 9, 2, 0, 0])
    );
}

#[test]
fn record_navigation_distinguishes_identically_named_fields() {
    let source = "record Item { count: u8, id: u8 }\nrecord Order { count: u8 }\nfn add(i: Item, o: Order) -> Item { Item { count: i.count + o.count, ..i } }";
    let uri = "file:///example.gilt";
    let mut messages = vec![
        json!({"method":"initialize","id":0}),
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}),
    ];
    let line = source.lines().last().unwrap();
    for (id, method, column, new) in [
        (1, "definition", line.find("i.count").unwrap() + 2, ""),
        (2, "rename", line.find("count").unwrap(), "quantity"),
        (3, "rename", line.find("count").unwrap(), "id"),
        (4, "rename", line.find("Item").unwrap(), "Stock"),
    ] {
        messages.push(json!({"method":format!("textDocument/{method}"),"id":id,"params":{"textDocument":{"uri":uri},"position":{"line":2,"character":column},"newName":new}}));
    }
    let results = request(messages);
    assert_eq!(
        results[1]["range"]["start"],
        json!({"line":0,"character":14})
    );
    let edits = results[2]["documentChanges"][0]["edits"]
        .as_array()
        .unwrap();
    assert_eq!(edits.len(), 3);
    let changes = results[2]["documentChanges"].as_array().unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0]["textDocument"]["uri"], uri);
    let mut renamed = source.to_owned();
    for edit in edits.iter().rev() {
        let offset = |end: &str| {
            let pos = &edit["range"][end];
            source
                .split_inclusive('\n')
                .take(pos["line"].as_u64().unwrap() as usize)
                .map(str::len)
                .sum::<usize>()
                + pos["character"].as_u64().unwrap() as usize
        };
        renamed.replace_range(
            offset("start")..offset("end"),
            edit["newText"].as_str().unwrap(),
        );
    }
    assert_eq!(
        renamed,
        "record Item { quantity: u8, id: u8 }\nrecord Order { count: u8 }\nfn add(i: Item, o: Order) -> Item { Item { quantity: i.quantity + o.count, ..i } }"
    );
    let formatted = gilt::syntax::format(&renamed).unwrap();
    assert_eq!(gilt::syntax::format(&formatted).unwrap(), formatted);
    let original = gilt::syntax::parse(source).unwrap();
    let review = serde_json::to_string(&gilt::baseline::snapshot(&original)).unwrap();
    let mut candidate = gilt::syntax::parse(&formatted).unwrap();
    gilt::engine::typecheck(&mut candidate).unwrap();
    assert_eq!(
        gilt::baseline::compare(&candidate, &review)
            .unwrap_err()
            .code,
        "contract-changed"
    );
    assert_eq!(
        edits[2]["range"]["start"]["character"],
        line.find("i.count").unwrap() + 2
    );
    assert!(results[3].is_null());
    assert_eq!(
        results[4]["documentChanges"][0]["edits"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
}

#[test]
fn edited_specialized_callers_report_the_same_field_error_as_a_fresh_open() {
    let uri = "file:///stock.gilt";
    let source = "record Item { count: u8 }\nrecord Entry<T> { value: T }\nfn count(e: Entry<Item>) -> u8 { e.value.count }";
    let changed = source.replacen("count:", "quantity:", 1);
    let open = |text: &str| json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":text}}});
    let diagnostics = |messages: Vec<Value>| {
        responses(messages)
            .into_iter()
            .filter(|m| m["method"] == "textDocument/publishDiagnostics")
            .map(|m| m["params"]["diagnostics"].clone())
            .collect::<Vec<_>>()
    };
    let clean = diagnostics(vec![open(&changed)]);
    let edited = diagnostics(vec![
        open(source),
        json!({"method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":changed}]}}),
    ]);
    assert_eq!(edited[0], json!([]));
    assert_eq!(edited[1], clean[0]);
    assert_eq!(clean[0][0]["range"]["start"]["line"], 2);
    assert!(clean[0][0]["message"].as_str().unwrap().contains("count"));
}

#[test]
fn function_requests_follow_calls_in_contracts_bodies_and_tests() {
    let source = "// 🦀 Some(true)\nfn Some(x:bool)->bool{x}\nfn wrap(Some:bool)->bool ensures Some(result); { ((Some(Some))) }\nfn lift(x:bool)->Option<bool>{Some(x)}\ntest example {Some(true)}";
    let uri = "file:///example.gilt";
    let mut messages = vec![
        json!({"method":"initialize","id":0}),
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}),
    ];
    for (i, (method, line, column, new)) in [
        ("definition", 2, 51, ""),
        ("references", 1, 3, ""),
        ("rename", 4, 15, "identity"),
        ("rename", 1, 4, "wrap"),
        ("rename", 1, 4, "true"),
        ("rename", 1, 4, "Ok"),
        ("definition", 3, 31, ""),
        ("definition", 2, 57, ""),
        ("completion", 4, 15, ""),
    ]
    .into_iter()
    .enumerate()
    {
        messages.push(json!({"method":format!("textDocument/{method}"),"id":i+1,"params":{"textDocument":{"uri":uri},"position":{"line":line,"character":column},"newName":new,"context":{"includeDeclaration":false}}}));
    }
    messages.extend([
        json!({"method":"shutdown","id":10}),
        json!({"method":"exit"}),
    ]);
    let results = request(messages);
    assert_eq!(
        results[0]["capabilities"]["renameProvider"]["prepareProvider"],
        true
    );
    assert_eq!(
        results[1]["range"]["start"],
        json!({"line":1,"character":3})
    );
    assert_eq!(results[2].as_array().unwrap().len(), 3);
    let edits = results[3]["changes"][uri].as_array().unwrap();
    assert_eq!(edits.len(), 4);
    for (edit, (line, column)) in edits.iter().zip([(1, 3), (2, 33), (2, 51), (4, 14)]) {
        assert_eq!(
            edit["range"]["start"],
            json!({"line":line,"character":column})
        );
        assert_eq!(edit["newText"], "identity");
    }
    assert!(results[4..8].iter().all(Value::is_null));
    assert_eq!(
        results[8]["range"]["start"],
        json!({"line":2,"character":8})
    );
    assert_eq!(results[9][1]["label"], "wrap");
}

#[test]
fn parameter_references_stay_in_the_declaring_function() {
    let source = "fn f(x:bool)->bool requires x; ensures result == x; { ((x)) }\nfn g(x:u8)->u8{x}";
    let uri = "file:///example.gilt";
    let results = request([
        json!({"method":"initialize","id":0}),
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}),
        json!({"method":"textDocument/references","id":1,"params":{"textDocument":{"uri":uri},"position":{"line":0,"character":28},"context":{"includeDeclaration":true}}}),
        json!({"method":"textDocument/hover","id":2,"params":{"textDocument":{"uri":uri},"position":{"line":1,"character":15}}}),
    ]);
    let locations = [5,28,49,56].map(|column| json!({"uri":uri,"range":{"start":{"line":0,"character":column},"end":{"line":0,"character":column+1}}}));
    assert_eq!(results[1], json!(locations));
    assert_eq!(results[2]["contents"]["value"], "x: u8");
}

#[test]
fn enum_hover_and_payload_rename_preserve_case_names() {
    let source = "enum Error { Missing, Low(u8), High(u8) }\nfn f(e:Error)->u8{match e {\nLow(n)=>n, High(n)=>n, Missing=>0 }}";
    let uri = "file:///example.gilt";
    let results = request([
        json!({"method":"initialize","id":0}),
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}),
        json!({"method":"textDocument/hover","id":1,"params":{"textDocument":{"uri":uri},"position":{"line":1,"character":5}}}),
        json!({"method":"textDocument/hover","id":2,"params":{"textDocument":{"uri":uri},"position":{"line":2,"character":8}}}),
        json!({"method":"textDocument/rename","id":3,"params":{"textDocument":{"uri":uri},"position":{"line":2,"character":4},"newName":"amount"}}),
        json!({"method":"textDocument/rename","id":4,"params":{"textDocument":{"uri":uri},"position":{"line":2,"character":4},"newName":"Missing"}}),
    ]);
    assert_eq!(results[1]["contents"]["value"], "e: Error");
    assert_eq!(results[2]["contents"]["value"], "n: u8");
    let edits = results[3]["documentChanges"][0]["edits"]
        .as_array()
        .unwrap();
    assert_eq!(edits.len(), 2);
    assert_eq!(edits[0]["range"]["start"]["character"], 4);
    assert_eq!(edits[1]["range"]["start"]["character"], 8);
    assert!(results[4].is_null());
}

#[test]
fn match_payloads_with_the_same_name_belong_to_separate_arms() {
    let source = "fn f(r:Result<u8,bool>)->bool{match r {\nErr(x) => x,\nOk(x) => ((x) == x)\n}}";
    let uri = "file:///example.gilt";
    let mut messages = vec![
        json!({"method":"initialize","id":0}),
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}),
    ];
    for (i, (method, line, column)) in [
        ("references", 1, 4),
        ("references", 2, 11),
        ("definition", 2, 17),
        ("hover", 1, 10),
        ("hover", 2, 3),
        ("rename", 2, 3),
        ("prepareRename", 2, 11),
    ]
    .into_iter()
    .enumerate()
    {
        messages.push(json!({"method":format!("textDocument/{method}"),"id":i+1,"params":{"textDocument":{"uri":uri},"position":{"line":line,"character":column},"newName":"other","context":{"includeDeclaration":false}}}));
    }
    let results = request(messages);
    let location = |line: i32, column: i32| json!({"uri":uri,"range":{"start":{"line":line,"character":column},"end":{"line":line,"character":column+1}}});
    assert_eq!(results[1], json!([location(1, 10)]));
    assert_eq!(results[2], json!([location(2, 11), location(2, 17)]));
    assert_eq!(results[3], location(2, 3));
    assert_eq!(results[4]["contents"]["value"], "x: bool");
    assert_eq!(results[5]["contents"]["value"], "x: u8");
    let edits =
        [3, 11, 17].map(|column| json!({"range":location(2,column)["range"],"newText":"other"}));
    assert_eq!(
        results[6],
        json!({"documentChanges":[{"textDocument":{"uri":uri,"version":1},"edits":edits}]})
    );
    assert_eq!(results[7], location(2, 11)["range"]);
}

#[test]
fn local_rename_rejects_capture_and_reserved_names() {
    let uri = "file:///example.gilt";
    let source = "fn f(x:bool,r:Option<bool>)->bool{match r {\nSome(y) => x == y, None => x }}";
    for (line, character, new) in [
        (0, 5, "y"),
        (0, 5, "r"),
        (1, 5, "x"),
        (1, 5, "result"),
        (0, 5, "match"),
        (0, 5, "Ok"),
        (0, 5, "if"),
        (0, 5, "1x"),
        (0, 5, "x-y"),
        (0, 5, ""),
        (0, 5, "decreases"),
        (0, 5, "_"),
    ] {
        let results = request([
            json!({"method":"initialize","id":0}),
            json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}),
            json!({"method":"textDocument/prepareRename","id":1,"params":{"textDocument":{"uri":uri},"position":{"line":line,"character":character}}}),
            json!({"method":"textDocument/rename","id":2,"params":{"textDocument":{"uri":uri},"position":{"line":line,"character":character},"newName":new}}),
        ]);
        assert!(results[1].is_object());
        assert!(results[2].is_null(), "{new}");
    }
}

#[test]
fn rename_protects_both_saved_and_unsaved_trusted_examples() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let manifest = |examples| {
        json!({"edition":1,"sources":["src"],"verify":{"proof":"required","contracts":"review.json","examples":{"src/f.gilt":examples}}}).to_string()
    };
    std::fs::write(root.join("gilt.json"), manifest("saved.gilt")).unwrap();
    for (text, character) in [
        ("fn f(x:bool)->bool{x}", 5),
        ("program { bytes data[8]; }", 16),
    ] {
        for file in [
            "new.gilt",
            "saved.gilt",
            "ordinary.gilt",
            "ordinary.gilt?x",
            "ordinary.gilt#x",
        ] {
            let uri = format!("file://{}/{file}", root.display());
            let results = request([
                json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":format!("file://{}/gilt.json",root.display()),"version":1,"text":manifest("new.gilt")}}}),
                json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":text}}}),
                json!({"method":"textDocument/prepareRename","id":1,"params":{"textDocument":{"uri":uri},"position":{"line":0,"character":character}}}),
                json!({"method":"textDocument/rename","id":2,"params":{"textDocument":{"uri":uri},"position":{"line":0,"character":character},"newName":"other"}}),
            ]);
            for result in results {
                assert_eq!(
                    result.is_object(),
                    file == "ordinary.gilt",
                    "{text}: {file}: {result}"
                );
            }
        }
    }
}

#[test]
fn parameter_rename_only_edits_the_current_source_revision() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let source = "fn f(x:bool)->bool requires x; ensures result == x; { ((x)) }\r\n// \"x\"\r\nfn g(x:u8)->u8{x}";
    let expected = "fn f(flag:bool)->bool requires flag; ensures result == flag; { ((flag)) }\r\n// \"x\"\r\nfn g(x:u8)->u8{x}";
    let manifest = json!({"edition":1,"sources":["src"],"verify":{"proof":"required","contracts":"review.json","examples":{"src/f.gilt":"review cases.gilt"}}});
    std::fs::write(root.join("gilt.json"), manifest.to_string()).unwrap();
    std::fs::create_dir(root.join("src")).unwrap();
    let path = root.join("src/f.gilt");
    std::fs::write(&path, source).unwrap();
    std::fs::write(root.join("review.json"), "{}").unwrap();
    std::fs::write(root.join("review cases.gilt"), source).unwrap();
    let rename = |uri: &str| {
        request([
            json!({"method":"initialize","id":0}),
            json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":""}}}),
            json!({"method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":7},"contentChanges":[{"text":source}]}}),
            json!({"method":"textDocument/prepareRename","id":1,"params":{"textDocument":{"uri":uri},"position":{"line":0,"character":28}}}),
            json!({"method":"textDocument/rename","id":2,"params":{"textDocument":{"uri":uri},"position":{"line":0,"character":28},"newName":"flag"}}),
        ])
    };
    let uri = format!("file://{}", path.display());
    let results = rename(&uri);
    let change = &results[2]["documentChanges"][0];
    assert_eq!(change["textDocument"], json!({"uri":uri,"version":7}));
    let mut edited = source.to_owned();
    for edit in change["edits"].as_array().unwrap().iter().rev() {
        let column = |end: &str| edit["range"][end]["character"].as_u64().unwrap() as usize;
        edited.replace_range(
            column("start")..column("end"),
            edit["newText"].as_str().unwrap(),
        );
    }
    assert_eq!(edited, expected);
    std::fs::write(&path, edited).unwrap();
    assert!(
        std::process::Command::new(env!("CARGO_BIN_EXE_gilt"))
            .arg("check")
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    for file in ["review%20cases.gilt", "review.json"] {
        let results = rename(&format!("file://{}/{file}", root.display()));
        assert!(
            results[1..].iter().all(Value::is_null),
            "{file}: {results:?}"
        );
    }
    #[cfg(unix)]
    {
        std::fs::hard_link(root.join("review cases.gilt"), root.join("alias.gilt")).unwrap();
        let results = rename(&format!("file://{}/alias.gilt", root.display()));
        assert!(results[1..].iter().all(Value::is_null));
    }
    assert_eq!(
        std::fs::read_to_string(root.join("review.json")).unwrap(),
        "{}"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("review cases.gilt")).unwrap(),
        source
    );
}

#[test]
fn formatting_uses_the_first_supported_position_encoding() {
    let uri = "file:///example.gilt";
    for (offers, encoding, end) in [
        (json!(["other", "utf-8", "utf-16"]), "utf-8", 8),
        (json!(["utf-32"]), "utf-32", 5),
        (json!(["other"]), "utf-16", 6),
        (Value::Null, "utf-16", 6),
    ] {
        let results = request([
            json!({"method":"initialize","id":0,"params":{"capabilities":{"general":{"positionEncodings":offers}}}}),
            json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":"//! 😀"}}}),
            json!({"method":"textDocument/formatting","id":1,"params":{"textDocument":{"uri":uri}}}),
        ]);
        assert_eq!(results[0]["capabilities"]["positionEncoding"], encoding);
        assert_eq!(
            results[1][0]["range"]["end"],
            json!({"line":0,"character":end})
        );
    }
}

#[cfg(feature = "editor")]
#[test]
fn integer_alias_hover_survives_a_formatting_error_in_another_declaration() {
    let uri = "file:///example.gilt";
    let source = "fn bad(x: byte) -> byte {}\nfn byte(x: uint8) -> byte { x }";
    let messages = responses([
        json!({"method":"initialize","id":0}),
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}),
        json!({"method":"textDocument/formatting","id":1,"params":{"textDocument":{"uri":uri}}}),
        json!({"method":"textDocument/hover","id":2,"params":{"textDocument":{"uri":uri},"position":{"line":1,"character":12}}}),
    ]);
    let response = |id: i32| messages.iter().find(|m| m["id"] == id).unwrap();
    assert_eq!(response(1)["error"]["code"], -32603);
    assert_eq!(
        response(2)["result"]["contents"]["value"],
        "uint8: u8 (0 through 255)"
    );
}

#[cfg(feature = "editor")]
#[test]
fn recovered_hover_distinguishes_a_function_and_its_parameter() {
    let uri = "file:///example.gilt";
    let source = "fn bad(f:u8)->u8{}\r\n😀 fn f(f:bool)->bool{f}\ntest check { f(true) }";
    let results = request([
        json!({"method":"initialize","id":0}),
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}),
        json!({"method":"textDocument/hover","id":1,"params":{"textDocument":{"uri":uri},"position":{"line":2,"character":13}}}),
        json!({"method":"textDocument/hover","id":2,"params":{"textDocument":{"uri":uri},"position":{"line":1,"character":8}}}),
        json!({"method":"textDocument/definition","id":3,"params":{"textDocument":{"uri":uri},"position":{"line":1,"character":22}}}),
        json!({"method":"textDocument/hover","id":4,"params":{"textDocument":{"uri":uri},"position":{"line":0,"character":7}}}),
    ]);
    assert_eq!(results[1]["contents"]["value"], "fn f(f:bool)->bool");
    assert_eq!(results[2]["contents"]["value"], "f: bool");
    assert_eq!(
        results[3]["range"]["start"],
        json!({"line":1,"character":8})
    );
    assert!(results[4].is_null());
}

#[cfg(feature = "editor")]
#[test]
fn navigation_keeps_original_ranges_after_an_incomplete_declaration() {
    let uri = "file:///example.gilt";
    let edited = "fn missing()->bool{ }\r\n// fn fake()->bool{true}\n😀 fn f()->bool{true} fn g()->bool{f()}";
    for (encoding, start, call) in [("utf-16", 6, 35), ("utf-8", 8, 37), ("utf-32", 5, 34)] {
        let results = request([
            json!({"method":"initialize","id":0,"params":{"capabilities":{"general":{"positionEncodings":[encoding]}}}}),
            json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":"fn missing()->bool{true}\r\n// old\n😃 fn f()->bool{true} fn g()->bool{f()}"}}}),
            json!({"method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":edited}]}}),
            json!({"method":"textDocument/documentSymbol","id":1,"params":{"textDocument":{"uri":uri}}}),
            json!({"method":"textDocument/definition","id":2,"params":{"textDocument":{"uri":uri},"position":{"line":2,"character":call}}}),
            json!({"method":"textDocument/definition","id":3,"params":{"textDocument":{"uri":uri},"position":{"line":0,"character":3}}}),
            json!({"method":"textDocument/references","id":4,"params":{"textDocument":{"uri":uri},"position":{"line":2,"character":start}}}),
            json!({"method":"textDocument/rename","id":5,"params":{"textDocument":{"uri":uri},"position":{"line":2,"character":start},"newName":"h"}}),
        ]);
        let range = |column: i32| json!({"start":{"line":2,"character":column},"end":{"line":2,"character":column+1}});
        assert_eq!(results[1].as_array().unwrap().len(), 2);
        assert_eq!(results[1][0]["selectionRange"], range(start));
        assert_eq!(results[2], json!({"uri":uri,"range":range(start)}));
        assert!(results[3].is_null());
        assert_eq!(results[4], json!([{"uri":uri,"range":range(call)}]));
        assert!(results[5].is_null());
    }
}

fn assert_rename(message: &Value, path: &str) {
    let text = message.as_str().unwrap();
    assert!(text.contains(path), "{text}");
    assert!(text.to_lowercase().contains("rename"), "{text}");
    assert!(text.contains(".gilt"), "{text}");
}

#[test]
fn legacy_buffers_report_the_decoded_path_until_renamed() {
    for old in [
        "file:/bad%20name%2Eproof",
        "FILE:///bad%20name%2Eproof",
        "file:///bad%20name%2Eproof",
        "file://localhost/bad%20name%2Eproof",
        "file://LOCAL%68OST/bad%20name%2Eproof",
    ] {
        check_legacy_rename(old);
    }
}

#[test]
fn remote_and_non_file_buffers_do_not_resolve_to_local_paths() {
    for uri in [
        "file://localhost.example/bad.proof",
        "FILE://remote/bad.proof",
        "untitled:/bad.proof",
    ] {
        let results = request([
            json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":"fn remote()->bool{true}"}}}),
            json!({"id":1,"method":"textDocument/documentSymbol","params":{"textDocument":{"uri":uri}}}),
        ]);
        assert_eq!(results[0][0]["name"], "remote", "{uri}");
    }
}

fn check_legacy_rename(old: &str) {
    let new = "file:///fixed.gilt";
    let messages = responses([
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":old,"version":1,"text":"program { assert(0); }"}}}),
        json!({"method":"textDocument/didChange","params":{"textDocument":{"uri":old,"version":2},"contentChanges":[{"text":"fn edited()->bool{true}"}]}}),
        json!({"id":1,"method":"textDocument/documentSymbol","params":{"textDocument":{"uri":old}}}),
        json!({"id":2,"method":"gilt/verify","params":{"textDocument":{"uri":old,"version":2}}}),
        json!({"method":"workspace/didRenameFiles","params":{"files":[{"oldUri":old,"newUri":new}]}}),
        json!({"id":3,"method":"textDocument/documentSymbol","params":{"textDocument":{"uri":new}}}),
        json!({"method":"workspace/didRenameFiles","params":{"files":[{"oldUri":new,"newUri":old}]}}),
        json!({"id":4,"method":"textDocument/formatting","params":{"textDocument":{"uri":old}}}),
    ]);
    let result = |id: u32| messages.iter().find(|m| m["id"] == id).unwrap();
    let diagnostics: Vec<_> = messages
        .iter()
        .filter(|m| m["params"]["uri"] == old)
        .collect();
    assert_eq!(diagnostics.len(), 4);
    for i in [0, 1, 3] {
        assert_rename(
            &diagnostics[i]["params"]["diagnostics"][0]["message"],
            "/bad name.proof",
        );
    }
    assert_eq!(diagnostics[2]["params"]["diagnostics"], json!([]));
    assert_rename(&result(1)["error"]["message"], "/bad name.proof");
    assert_eq!(result(2)["result"]["status"], "blocked");
    assert_rename(
        &result(2)["result"]["diagnostics"][0]["message"],
        "/bad name.proof",
    );
    assert_eq!(result(3)["result"][0]["name"], "edited");
    assert_rename(&result(4)["error"]["message"], "/bad name.proof");
}

#[cfg(feature = "editor")]
#[test]
fn recovery_resumes_only_after_renaming_a_legacy_document() {
    let old = "file:///broken.proof";
    let new = "file:///broken.gilt";
    let messages = responses([
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":old,"version":1,"text":"fn bad(x: byte) -> byte {}\nfn good()->bool{true}"}}}),
        json!({"id":1,"method":"textDocument/documentSymbol","params":{"textDocument":{"uri":old}}}),
        json!({"method":"workspace/didRenameFiles","params":{"files":[{"oldUri":old,"newUri":new}]}}),
        json!({"id":2,"method":"textDocument/documentSymbol","params":{"textDocument":{"uri":new}}}),
    ]);
    assert_rename(&messages[1]["error"]["message"], "/broken.proof");
    assert_eq!(messages.last().unwrap()["result"][0]["name"], "good");
}

fn request(messages: impl IntoIterator<Item = Value>) -> Vec<Value> {
    responses(messages)
        .into_iter()
        .filter(|m| m.get("id").is_some())
        .map(|m| m["result"].clone())
        .collect()
}

fn responses(messages: impl IntoIterator<Item = Value>) -> Vec<Value> {
    let mut input = Vec::new();
    for message in messages {
        let body = message.to_string();
        input.extend(format!("Content-Length: {}\r\n\r\n{body}", body.len()).bytes());
    }
    serve(&input[..])
}

fn serve(input: impl std::io::BufRead) -> Vec<Value> {
    let mut output = Vec::new();
    gilt::lsp::serve(input, &mut output).unwrap();
    let output = String::from_utf8(output).unwrap();
    output
        .split("Content-Length: ")
        .skip(1)
        .map(|part| serde_json::from_str::<Value>(part.split_once("\r\n\r\n").unwrap().1).unwrap())
        .collect()
}
