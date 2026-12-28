use super::{json, request};
use std::fs;

#[test]
fn renamed_open_provider_follows_the_manifest_and_stops_at_an_edition_one_project() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let uri = |name: &str| format!("file://{}/{name}", root.display());
    let old = uri("old.gilt");
    let new = uri("new.gilt");
    let manifest = uri("modules.json");
    let definition = |id: i32, file: &str| json!({"method":"textDocument/definition","id":id,"params":{"textDocument":{"uri":uri(file)},"position":{"line":0,"character":13}}});
    fs::create_dir(root.join("nested")).unwrap();
    fs::write(root.join("nested/gilt.json"), r#"{"edition":1,"sources":["a.gilt"],"verify":{"contracts":"contracts.json","proof":"required"}}"#).unwrap();
    let results = request([
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":manifest,"version":1,"text":r#"[{"file":"old.gilt"},{"file":"b.gilt","imports":[0]}]"#}}}),
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":old,"version":1,"text":"fn f()->bool{true}"}}}),
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri("b.gilt"),"version":1,"text":"fn g()->bool{f()}"}}}),
        definition(1, "b.gilt"),
        json!({"method":"workspace/didRenameFiles","params":{"files":[{"oldUri":old,"newUri":new}]}}),
        definition(2, "b.gilt"),
        json!({"method":"textDocument/didChange","params":{"textDocument":{"uri":manifest,"version":2},"contentChanges":[{"text":r#"[{"file":"new.gilt"},{"file":"b.gilt","imports":[0]},{"file":"nested/a.gilt","imports":[0]}]"#}]}}),
        definition(3, "b.gilt"),
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri("nested/a.gilt"),"version":1,"text":"fn g()->bool{f()}"}}}),
        definition(4, "nested/a.gilt"),
    ]);
    assert_eq!(results[0]["uri"], old);
    assert!(results[1].is_null());
    assert_eq!(results[2]["uri"], new);
    assert!(results[3].is_null());
}

#[test]
fn references_follow_only_direct_unambiguous_imports_in_the_current_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let uri = |name: &str| format!("file://{}/{name}", root.display());
    let provider = uri("a.gilt");
    let manifest = uri("modules.json");
    let saved = r#"[{"file":"a.gilt"},{"file":"b.gilt","imports":[0]},{"file":"c.gilt","imports":[1]},{"file":"d.gilt"},{"file":"e.gilt","imports":[0,3]}]"#;
    fs::write(root.join("modules.json"), saved).unwrap();
    for file in ["b.gilt", "c.gilt", "e.gilt"] {
        fs::write(root.join(file), "fn g()->bool{f()}").unwrap();
    }
    fs::write(root.join("d.gilt"), "fn f()->bool{false}").unwrap();
    let refs = |id: i32, include: bool| json!({"method":"textDocument/references","id":id,"params":{"textDocument":{"uri":provider},"position":{"line":0,"character":3},"context":{"includeDeclaration":include}}});
    let results = request([
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":provider,"version":1,"text":"fn f()->bool{true}"}}}),
        refs(1, false),
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":manifest,"version":1,"text":r#"[{"file":"a.gilt"},{"file":"b.gilt"}]"#}}}),
        refs(2, true),
        json!({"method":"textDocument/didChange","params":{"textDocument":{"uri":manifest,"version":2},"contentChanges":[{"text":saved}]}}),
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri("b.gilt"),"version":1,"text":"\nfn g()->bool{f()}"}}}),
        refs(3, true),
        json!({"method":"textDocument/references","id":4,"params":{"textDocument":{"uri":uri("b.gilt")},"position":{"line":1,"character":13}}}),
    ]);
    let location = |file: &str, line: i32, col: i32| json!({"uri":uri(file),"range":{"start":{"line":line,"character":col},"end":{"line":line,"character":col+1}}});
    let declaration = location("a.gilt", 0, 3);
    assert_eq!(results[0], json!([location("b.gilt", 0, 13)]));
    assert_eq!(results[1], json!([declaration]));
    assert_eq!(results[2], json!([declaration, location("b.gilt", 1, 13)]));
    assert_eq!(results[3], json!([location("b.gilt", 1, 13)]));
}

#[test]
fn definition_tracks_the_open_provider_then_returns_to_disk() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(
        root.join("modules.json"),
        r#"[{"file":"a file.proof"},{"file":"b.gilt","imports":[0]}]"#,
    )
    .unwrap();
    let saved = "fn id(x:bool)->bool{x}";
    fs::write(root.join("a file.proof"), saved).unwrap();
    let provider = format!("file://{}/a%20file.proof", root.display());
    let caller = format!("file://{}/b.gilt", root.display());
    let definition = |id: i32| json!({"method":"textDocument/definition","id":id,"params":{"textDocument":{"uri":caller},"position":{"line":0,"character":16}}});
    let results = request([
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":caller,"version":1,"text":"fn f()->bool{ ((id(true))) }"}}}),
        definition(1),
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":provider,"version":1,"text":saved}}}),
        json!({"method":"textDocument/didChange","params":{"textDocument":{"uri":provider,"version":2},"contentChanges":[{"text":"// edited\r\nfn id(x:u8)->u8{x}"}]}}),
        definition(2),
        json!({"method":"textDocument/didChange","params":{"textDocument":{"uri":provider,"version":3},"contentChanges":[{"text":"fn other()->bool{true}"}]}}),
        definition(3),
        json!({"method":"textDocument/didClose","params":{"textDocument":{"uri":provider}}}),
        definition(4),
    ]);
    let location = |line: i32| json!({"uri":provider,"range":{"start":{"line":line,"character":3},"end":{"line":line,"character":5}}});
    assert_eq!(
        results,
        [location(0), location(1), json!(null), location(0)]
    );
}
