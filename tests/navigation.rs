use serde_json::{Value, json};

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
    let mut input = Vec::new();
    for message in messages {
        let body = message.to_string();
        input.extend(format!("Content-Length: {}\r\n\r\n{body}", body.len()).bytes());
    }
    let mut output = Vec::new();
    gilt::lsp::serve(&input[..], &mut output).unwrap();
    let output = String::from_utf8(output).unwrap();
    let results: Vec<_> = output
        .split("Content-Length: ")
        .skip(1)
        .map(|part| serde_json::from_str::<Value>(part.split_once("\r\n\r\n").unwrap().1).unwrap())
        .filter(|m| m.get("id").is_some())
        .map(|m| m["result"].clone())
        .collect();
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
