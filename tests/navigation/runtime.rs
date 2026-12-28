use super::{Value, json, request};

const URI: &str = "file:///loop.gilt";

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
