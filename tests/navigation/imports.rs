use super::{json, request};
use std::fs;

#[test]
fn legacy_module_blocks_local_navigation_and_verification_until_repaired() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let uri = format!("file://{}/b.gilt", root.display());
    let manifest = format!("file://{}/modules.json", root.display());
    let modules = r#"[{"file":"a.proof"},{"file":"b.gilt","imports":[0]}]"#;
    fs::write(root.join("modules.json"), modules).unwrap();
    fs::write(root.join("a.gilt"), "fn f()->bool{true}").unwrap();
    let messages = super::responses([
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":"fn g()->bool{f()}"}}}),
        json!({"id":1,"method":"textDocument/documentSymbol","params":{"textDocument":{"uri":uri}}}),
        json!({"id":2,"method":"gilt/verify","params":{"textDocument":{"uri":uri,"version":1}}}),
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":manifest,"version":1,"text":modules.replace("a.proof","a.gilt")}}}),
        json!({"id":3,"method":"textDocument/definition","params":{"textDocument":{"uri":uri},"position":{"line":0,"character":13}}}),
    ]);
    super::assert_rename(
        &messages[0]["params"]["diagnostics"][0]["message"],
        "a.proof",
    );
    super::assert_rename(&messages[1]["error"]["message"], "a.proof");
    assert_eq!(messages[2]["result"]["status"], "blocked");
    super::assert_rename(
        &messages[2]["result"]["diagnostics"][0]["message"],
        "a.proof",
    );
    assert_eq!(messages[3]["params"]["diagnostics"], json!([]));
    assert_eq!(
        messages[4]["result"]["uri"],
        format!("file://{}/a.gilt", root.display())
    );
}

#[test]
fn forward_imports_leave_local_editor_requests_and_runtime_diagnostics_available() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(
        root.join("modules.json"),
        r#"[{"file":"a.gilt","imports":[1]},{"file":"b.gilt"}]"#,
    )
    .unwrap();
    let uri = format!("file://{}/a.gilt", root.display());
    let runtime = "program { print(\"ok\"); ☃ }";
    let messages = super::responses([
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":"fn f()->bool{true}"}}}),
        json!({"id":1,"method":"textDocument/documentSymbol","params":{"textDocument":{"uri":uri}}}),
        json!({"id":2,"method":"textDocument/formatting","params":{"textDocument":{"uri":uri}}}),
        json!({"method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":runtime}]}}),
    ]);
    assert_eq!(messages[0]["params"]["diagnostics"], json!([]));
    assert_eq!(messages[1]["result"][0]["name"], "f");
    assert!(messages[2]["result"][0]["newText"].is_string());
    assert_eq!(
        messages[3]["params"]["diagnostics"][0]["data"],
        json!(gilt::runtime::emit(runtime).unwrap_err())
    );
}

#[test]
fn watched_manifest_changes_publish_and_clear_legacy_path_diagnostics() {
    use std::io::{self, BufReader, Cursor, Read};

    struct Messages<I> {
        pending: I,
        current: Cursor<Vec<u8>>,
    }

    impl<I: Iterator<Item = super::Value>> Read for Messages<I> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.current.position() == self.current.get_ref().len() as u64 {
                let Some(message) = self.pending.next() else {
                    return Ok(0);
                };
                let body = message.to_string();
                self.current = Cursor::new(
                    format!("Content-Length: {}\r\n\r\n{body}", body.len()).into_bytes(),
                );
            }
            self.current.read(buf)
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let uri = format!("file://{}/b.gilt", root.display());
    let manifest = root.join("modules.json");
    let project = root.join("gilt.json");
    let valid = r#"[{"file":"a.gilt"},{"file":"b.gilt"}]"#;
    let legacy = r#"[{"file":"a.proof"},{"file":"b.gilt"}]"#;
    fs::write(&manifest, valid).unwrap();
    let open = json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":"fn g()->bool{true}"}}});
    let changes = [
        (&manifest, 2, Some(legacy)),
        (&project, 1, Some(r#"{"edition":1,"sources":["src"]}"#)),
        (&project, 3, None),
        (&manifest, 2, Some(valid)),
    ].into_iter().map(|(path, kind, contents)| {
        match contents {
            Some(text) => fs::write(path, text).unwrap(),
            None => fs::remove_file(path).unwrap(),
        }
        json!({"method":"workspace/didChangeWatchedFiles","params":{"changes":[{"uri":format!("file://{}",path.display()),"type":kind}]}})
    });
    let replies = super::serve(BufReader::new(Messages {
        pending: std::iter::once(open).chain(changes),
        current: Cursor::default(),
    }));
    assert_eq!(replies.len(), 5);
    for reply in &replies {
        assert_eq!(reply["method"], "textDocument/publishDiagnostics");
        assert_eq!(reply["params"]["uri"], uri);
        assert_eq!(reply["params"]["version"], 1);
    }
    for i in [0, 2, 4] {
        assert_eq!(replies[i]["params"]["diagnostics"], json!([]));
    }
    for i in [1, 3] {
        super::assert_rename(
            &replies[i]["params"]["diagnostics"][0]["message"],
            "a.proof",
        );
    }
}

#[test]
fn duplicate_provider_uris_block_verification_without_hiding_other_overlays() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let uri = |name: &str| format!("file://{}/{name}", root.display());
    let alias = format!("file:{}/a.gilt", root.display());
    let open = |uri: String, text: &str| json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":text}}});
    fs::write(root.join("a.gilt"), "fn f()->bool{true}").unwrap();
    let replies = super::responses([
        open(
            uri("modules.json"),
            r#"[{"file":"a.gilt"},{"file":"b.gilt","imports":[0]},{"file":"c.gilt"},{"file":"d.gilt","imports":[2]}]"#,
        ),
        open(uri("a.gilt"), "fn f()->bool{true}"),
        open(uri("b.gilt"), "fn g()->bool{f()}"),
        open(uri("d.gilt"), "fn h()->bool{k()}"),
        open(alias.clone(), "fn f()->bool{false}"),
        json!({"id":1,"method":"gilt/verify","params":{"textDocument":{"uri":uri("a.gilt"),"version":1}}}),
        open(uri("c.gilt"), "fn k()->bool{true}"),
        json!({"id":2,"method":"textDocument/definition","params":{"textDocument":{"uri":uri("d.gilt")},"position":{"line":0,"character":13}}}),
        json!({"method":"textDocument/didClose","params":{"textDocument":{"uri":alias}}}),
    ]);
    let diagnostics = |name: &str| {
        replies
            .iter()
            .filter(|reply| reply["params"]["uri"] == uri(name))
            .map(|reply| &reply["params"]["diagnostics"])
            .collect::<Vec<_>>()
    };
    let b = diagnostics("b.gilt");
    assert_eq!(b.len(), 3);
    assert_eq!(b[0], &json!([]));
    assert_eq!(b[1][0]["code"], "name");
    assert_eq!(b[2], &json!([]));
    let d = diagnostics("d.gilt");
    assert_eq!(d.len(), 2);
    assert_eq!(d[0][0]["code"], "name");
    assert_eq!(d[1], &json!([]));
    let result = |id: i64| &replies.iter().find(|r| r["id"] == id).unwrap()["result"];
    assert_eq!(result(1)["status"], "blocked");
    assert_eq!(result(2)["uri"], uri("c.gilt"));
}

#[test]
fn nested_project_refreshes_parent_callers_when_it_opens_and_closes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("sub")).unwrap();
    fs::write(root.join("sub/a.gilt"), "fn f()->bool{true}").unwrap();
    fs::write(
        root.join("modules.json"),
        r#"[{"file":"sub/a.gilt"},{"file":"b.gilt","imports":[0]}]"#,
    )
    .unwrap();
    let caller = format!("file://{}/b.gilt", root.display());
    let project = format!("file://{}/sub/gilt.json", root.display());
    let replies = super::responses([
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":caller,"version":1,"text":"fn g()->bool{f()}"}}}),
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":project,"version":1,"text":r#"{"edition":1,"sources":["a.gilt"]}"#}}}),
        json!({"method":"textDocument/didClose","params":{"textDocument":{"uri":project}}}),
    ]);
    let diagnostics: Vec<_> = replies
        .iter()
        .filter(|reply| reply["params"]["uri"] == caller)
        .map(|reply| &reply["params"]["diagnostics"])
        .collect();
    assert_eq!(diagnostics.len(), 3);
    assert_eq!(diagnostics[0], &json!([]));
    assert_eq!(diagnostics[1][0]["code"], "name");
    assert_eq!(diagnostics[2], &json!([]));
}

#[test]
fn manifest_edits_refresh_callers_without_gilt_diagnostics_on_json() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let uri = |name: &str| format!("file://{}/{name}", root.display());
    fs::write(root.join("a.gilt"), "fn f()->bool{true}").unwrap();
    let open = |name, text| json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri(name),"version":1,"text":text}}});
    let replies = super::responses([
        open("b.gilt", "fn g()->bool{f()}"),
        open(
            "modules.json",
            r#"[{"file":"a.gilt"},{"file":"b.gilt","imports":[0]}]"#,
        ),
        open(
            "gilt.json",
            r#"{"edition":1,"sources":["b.gilt"],"verify":{"contracts":"contracts.json","proof":"required"}}"#,
        ),
    ]);
    assert!(replies.iter().all(|r| r["params"]["uri"] == uri("b.gilt") || r["params"]["diagnostics"] == json!([])));
    let caller: Vec<_> = replies
        .iter()
        .filter(|r| r["params"]["uri"] == uri("b.gilt"))
        .map(|r| &r["params"]["diagnostics"])
        .collect();
    assert_eq!(caller[0][0]["code"], "name");
    assert_eq!(caller[1], &json!([]));
    assert_eq!(caller[2][0]["code"], "name");
}

#[test]
fn edition_one_overrides_modules_on_disk_and_in_the_editor() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let uri = |name: &str| format!("file://{}/{name}", root.display());
    fs::write(
        root.join("modules.json"),
        r#"[{"file":"a.gilt"},{"file":"b.gilt","imports":[0]}]"#,
    )
    .unwrap();
    fs::write(root.join("a.gilt"), "fn f()->bool{true}").unwrap();
    let manifest = r#"{"edition":1,"sources":["a.gilt","b.gilt"],"verify":{"contracts":"contracts.json","proof":"required"}}"#;
    let definition = |id| json!({"method":"textDocument/definition","id":id,"params":{"textDocument":{"uri":uri("b.gilt")},"position":{"line":0,"character":13}}});
    let caller = json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri("b.gilt"),"version":1,"text":"fn g()->bool{f()}"}}});
    let results = request([
        caller.clone(),
        definition(1),
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri("gilt.json"),"version":1,"text":manifest}}}),
        definition(2),
        json!({"method":"textDocument/didClose","params":{"textDocument":{"uri":uri("gilt.json")}}}),
        definition(3),
    ]);
    assert_eq!(results[0]["uri"], uri("a.gilt"));
    assert!(results[1].is_null());
    assert_eq!(results[2], results[0]);
    fs::write(root.join("gilt.json"), manifest).unwrap();
    assert!(request([caller, definition(4)])[0].is_null());
}

#[test]
fn caller_locals_use_the_current_import_signature() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let a = format!("file://{}/a.gilt", root.display());
    let b = format!("file://{}/b.gilt", root.display());
    fs::write(
        root.join("modules.json"),
        r#"[{"file":"a.gilt"},{"file":"b.gilt","imports":[0]}]"#,
    )
    .unwrap();
    fs::write(root.join("a.gilt"), "fn f(x:bool)->bool{x}").unwrap();
    let caller = "fn g(x:bool)->bool{f(x)}";
    let local = |id, method| json!({"method":format!("textDocument/{method}"),"id":id,"params":{"textDocument":{"uri":b},"position":{"line":0,"character":21},"context":{"includeDeclaration":true},"newName":"flag"}});
    let replies = super::responses([
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":b,"version":3,"text":caller}}}),
        local(1, "definition"),
        local(2, "references"),
        local(3, "hover"),
        local(4, "rename"),
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":a,"version":1,"text":"fn f(x:u8)->u8{x}"}}}),
        local(5, "rename"),
        json!({"method":"textDocument/didChange","params":{"textDocument":{"uri":a,"version":2},"contentChanges":[{"text":"fn f(flag:bool)->bool{flag}"}]}}),
        json!({"method":"textDocument/hover","id":7,"params":{"textDocument":{"uri":b},"position":{"line":0,"character":19}}}),
        local(8, "rename"),
        json!({"method":"textDocument/didClose","params":{"textDocument":{"uri":a}}}),
        local(6, "prepareRename"),
    ]);
    let diagnostics: Vec<_> = replies
        .iter()
        .filter(|r| r["params"]["uri"] == b)
        .map(|r| &r["params"]["diagnostics"])
        .collect();
    assert_eq!(diagnostics[0], &json!([]));
    let result = |id: i32| &replies.iter().find(|r| r["id"] == id).unwrap()["result"];
    assert_eq!(result(1)["range"]["start"]["character"], 5);
    assert_eq!(result(2).as_array().unwrap().len(), 2);
    assert_eq!(result(3)["contents"]["value"], "x: bool");
    let change = &result(4)["documentChanges"][0];
    assert_eq!(change["textDocument"]["version"], 3);
    assert_eq!(change["edits"].as_array().unwrap().len(), 2);
    assert!(diagnostics[1][0]["message"].is_string());
    assert!(result(5).is_null());
    assert_eq!(diagnostics[2], &json!([]));
    assert_eq!(result(7)["contents"]["value"], "fn f(flag:bool)->bool");
    assert_eq!(result(8), result(4));
    assert_eq!(diagnostics[3], &json!([]));
    assert_eq!(result(6)["start"]["character"], 21);
}

fn transactional_client() -> serde_json::Value {
    json!({"method":"initialize","id":0,"params":{"capabilities":{"workspace":{"workspaceEdit":{"documentChanges":true,"failureHandling":"textOnlyTransactional"}}}}})
}

#[test]
fn workspace_rename_never_falls_back_to_an_unversioned_declaration_edit() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let a = format!("file://{}/a.gilt", root.display());
    let b = format!("file://{}/b.gilt", root.display());
    let caller = "fn g()->bool{f()}";
    let path = root.join("b.gilt");
    fs::write(&path, caller).unwrap();
    let manifest = root.join("modules.json");
    fs::write(
        &manifest,
        r#"[{"file":"a.gilt"},{"file":"b.gilt","imports":[0]}]"#,
    )
    .unwrap();
    let preview = |client, open: Option<&str>, new: &str| {
        let mut messages = vec![
            client,
            json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":a,"version":1,"text":"fn f()->bool{true}"}}}),
        ];
        if let Some(text) = open {
            messages.push(json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":b,"version":2,"text":text}}}));
        }
        messages.push(json!({"method":"textDocument/rename","id":1,"params":{"textDocument":{"uri":a},"position":{"line":0,"character":3},"newName":new}}));
        request(messages).pop().unwrap()
    };
    assert!(preview(transactional_client(), Some(caller), "h").is_object());
    assert!(preview(transactional_client(), None, "h").is_null());
    assert!(preview(json!({"method":"initialize","id":0}), Some(caller), "h").is_null());
    assert!(preview(transactional_client(), Some("fn g()->bool{"), "h").is_null());
    assert!(preview(transactional_client(), Some(caller), "g").is_null());
    assert!(preview(transactional_client(), Some("fn g()->bool{true}"), "g").is_null());
    fs::write(
        &manifest,
        r#"[{"file":"a.gilt"},{"file":"other.gilt"},{"file":"b.gilt","imports":[0]}]"#,
    )
    .unwrap();
    assert!(preview(transactional_client(), Some(caller), "h").is_object());
    fs::write(
        &manifest,
        r#"[{"file":"a.gilt"},{"file":"other.gilt"},{"file":"b.gilt","imports":[0,1]}]"#,
    )
    .unwrap();
    assert!(preview(transactional_client(), Some(caller), "h").is_null());
    fs::write(root.join("other.gilt"), "fn f()->bool{false}").unwrap();
    assert!(preview(transactional_client(), Some(caller), "h").is_null());
    fs::write(root.join("other.gilt"), "fn x()->bool{false}").unwrap();
    assert!(preview(transactional_client(), Some(caller), "x").is_null());
    assert!(preview(transactional_client(), Some(caller), "h").is_object());
    let writable = path.metadata().unwrap().permissions();
    let mut readonly = writable.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&path, readonly).unwrap();
    assert!(preview(transactional_client(), Some(caller), "h").is_null());
    fs::set_permissions(&path, writable).unwrap();
    fs::write(
        root.join("gilt.json"),
        r#"{"edition":1,"sources":["a.gilt"],"verify":{"contracts":"b.gilt","proof":"required"}}"#,
    )
    .unwrap();
    assert!(preview(transactional_client(), Some(caller), "h").is_null());
    assert_eq!(fs::read_to_string(path).unwrap(), caller);
    fs::write(manifest, "[").unwrap();
    assert!(preview(transactional_client(), Some(caller), "h").is_null());
}

#[test]
fn workspace_rename_previews_one_transaction_for_the_open_revisions() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let manifest = root.join("modules.json");
    fs::write(
        &manifest,
        r#"[{"file":"a.gilt"},{"file":"b.gilt","imports":[0]}]"#,
    )
    .unwrap();
    let a = format!("file://{}/a.gilt", root.display());
    let b = format!("file://{}/b.gilt", root.display());
    let provider = "fn f()->bool{true}";
    let caller = "fn g()->bool ensures f(); {f()}";
    let updated = "fn g()->bool{ f()}";
    let preview = |id| json!({"method":"textDocument/rename","id":id,"params":{"textDocument":{"uri":b},"position":{"line":0,"character":21},"newName":"ready"}});
    let responses = super::responses([
        transactional_client(),
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":a,"version":3,"text":provider}}}),
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":b,"version":7,"text":caller}}}),
        json!({"method":"textDocument/prepareRename","id":1,"params":{"textDocument":{"uri":b},"position":{"line":0,"character":21}}}),
        preview(2),
        json!({"method":"textDocument/didChange","params":{"textDocument":{"uri":b,"version":8},"contentChanges":[{"text":updated}]}}),
        json!({"method":"textDocument/rename","id":3,"params":{"textDocument":{"uri":a},"position":{"line":0,"character":3},"newName":"ready"}}),
    ]);
    let result = |id: i32| &responses.iter().find(|r| r["id"] == id).unwrap()["result"];
    let range =
        |col: i32| json!({"start":{"line":0,"character":col},"end":{"line":0,"character":col+1}});
    assert_eq!(*result(1), range(21));
    let edit = |col| json!({"range":range(col),"newText":"ready"});
    let declaration = json!({"textDocument":{"uri":a,"version":3},"edits":[edit(3)]});
    assert_eq!(
        *result(2),
        json!({"documentChanges":[declaration,{"textDocument":{"uri":b,"version":7},"edits":[edit(21),edit(27)]}]})
    );
    assert!(responses.iter().any(|r| {
        r["method"] == "window/showMessage"
            && r["params"]["message"]
                .as_str()
                .unwrap()
                .contains("contract")
    }));
    let mut buffers = [(3, provider.to_string()), (8, updated.to_string())];
    let apply = |buffers: &mut [(i32, String)], preview: &serde_json::Value| {
        let changes = preview["documentChanges"].as_array().unwrap();
        assert_eq!(changes.len(), buffers.len());
        if changes
            .iter()
            .zip(buffers.iter())
            .any(|(c, (v, _))| c["textDocument"]["version"] != *v)
        {
            return false;
        }
        for (c, (_, text)) in changes.iter().zip(buffers) {
            for e in c["edits"].as_array().unwrap().iter().rev() {
                let offset = |end: &str| e["range"][end]["character"].as_u64().unwrap() as usize;
                text.replace_range(
                    offset("start")..offset("end"),
                    e["newText"].as_str().unwrap(),
                );
            }
        }
        true
    };
    assert!(!apply(&mut buffers, result(2)));
    assert_eq!(buffers[0].1, provider);
    assert_eq!(buffers[1].1, updated);
    assert!(apply(&mut buffers, result(3)));
    assert_eq!(buffers[0].1, "fn ready()->bool{true}");
    assert_eq!(buffers[1].1, "fn g()->bool{ ready()}");
    fs::write(root.join("a.gilt"), &buffers[0].1).unwrap();
    fs::write(root.join("b.gilt"), &buffers[1].1).unwrap();
    let check = std::process::Command::new(env!("CARGO_BIN_EXE_gilt"))
        .arg("workspace")
        .arg(manifest)
        .output()
        .unwrap();
    assert!(check.status.success(), "{check:?}");
}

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
        r#"[{"file":"a file.gilt"},{"file":"b.gilt","imports":[0]}]"#,
    )
    .unwrap();
    let saved = "fn id(x:bool)->bool{x}";
    fs::write(root.join("a file.gilt"), saved).unwrap();
    let provider = format!("file://{}/a%20file.gilt", root.display());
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
