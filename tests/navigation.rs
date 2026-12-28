use serde_json::{Value, json};

#[path = "navigation/runtime.rs"]
mod runtime;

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
    assert_eq!(results[0]["capabilities"]["renameProvider"], true);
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
    assert!(results[4..9].iter().all(Value::is_null));
    assert_eq!(results[9][1]["label"], "wrap");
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
fn navigation_keeps_original_ranges_after_an_incomplete_declaration() {
    let uri = "file:///example.proof";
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
    let mut output = Vec::new();
    gilt::lsp::serve(&input[..], &mut output).unwrap();
    let output = String::from_utf8(output).unwrap();
    output
        .split("Content-Length: ")
        .skip(1)
        .map(|part| serde_json::from_str::<Value>(part.split_once("\r\n\r\n").unwrap().1).unwrap())
        .collect()
}
