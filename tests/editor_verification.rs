use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Child, Command, Stdio},
    sync::mpsc::{Receiver, channel},
    thread,
    time::Duration,
};

const URI: &str = "file:///unsaved.gilt";
const SOURCE: &str = "fn identity(x:u64)->u64 ensures result == x; {x}";

#[test]
fn reading_program_requires_the_file_import_at_the_first_read() {
    let mut client = Client::open(Command::new(env!("CARGO_BIN_EXE_gilt")));
    let source = include_str!("../examples/reading/io.gilt");
    let missing = source.replace("import std.v1.file;", "");
    let diagnostics = client.change(2, &missing);
    let error = &diagnostics["params"]["diagnostics"][0];
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("import std.v1.file;")
    );
    assert_eq!(error["data"]["start"], missing.find("file.read").unwrap());
    assert_eq!(client.change(3, source)["params"]["diagnostics"], json!([]));
}

fn project() -> (tempfile::TempDir, String, String) {
    let dir = tempfile::tempdir().unwrap();
    assert!(
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .arg("init")
            .arg(dir.path())
            .status()
            .unwrap()
            .success()
    );
    let file = dir.path().join("src/main.gilt");
    let source = std::fs::read_to_string(&file).unwrap();
    (dir, format!("file://{}", file.display()), source)
}

#[test]
#[ignore = "requires Z3"]
fn unsaved_contract_changes_cannot_authorize_a_project_proof() {
    let (dir, uri, source) = project();
    let mut client = Client::open(Command::new(env!("CARGO_BIN_EXE_gilt")));
    client.send(json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source.replace('7',"8")}}}));
    assert_eq!(client.receive()["params"]["diagnostics"], json!([]));
    client.send(
        json!({"method":"gilt/verify","id":1,"params":{"textDocument":{"uri":uri,"version":1}}}),
    );
    let reply = client.receive();
    assert_eq!(reply["result"]["status"], "blocked", "{reply}");
    assert_eq!(
        reply["result"]["report"]["diagnostics"][0]["code"],
        "contract-changed"
    );
    client.send(json!({"method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":source}]}}));
    assert_eq!(client.receive()["params"]["diagnostics"], json!([]));
    client.send(
        json!({"method":"gilt/verify","id":2,"params":{"textDocument":{"uri":uri,"version":2}}}),
    );
    let result = &client.receive()["result"];
    assert_eq!(result["status"], "proved", "{result}");
    assert_eq!(result["protection"], "project");
    assert_eq!(
        result["replay"]["argv"],
        json!(["gilt", "verify", dir.path().join("src/main.gilt"), "--json"])
    );
    assert!(result["report"]["baseline_sha256"].is_string());
    std::fs::write(dir.path().join("contracts.json"), "{}").unwrap();
    let update = client.receive();
    assert_eq!(update["method"], "gilt/verificationInvalidated");
    assert_eq!(update["params"]["textDocument"], result["textDocument"]);
    client.send(
        json!({"method":"gilt/verify","id":3,"params":{"textDocument":{"uri":uri,"version":2}}}),
    );
    let blocked = client.receive();
    assert_eq!(blocked["result"]["status"], "blocked");
    assert_eq!(
        blocked["result"]["report"]["diagnostics"][0]["code"],
        "project-input"
    );
}

#[test]
#[ignore = "requires Z3"]
fn project_replay_preserves_the_mode_and_reviewed_contract() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("calls.gilt");
    let uri = format!("file://{}", file.display());
    let reviewed =
        "fn leaf()->u8 ensures result <= 1; {0}\nfn caller()->u8 ensures result == 0; {leaf()}";
    let contract = gilt::baseline::snapshot(&gilt::syntax::parse(reviewed).unwrap());
    std::fs::write(
        dir.path().join("gilt.json"),
        r#"{"edition":1,"sources":["calls.gilt"],"verify":{"contracts":"reviewed.json","proof":"required"}}"#,
    ).unwrap();
    std::fs::write(
        dir.path().join("reviewed.json"),
        json!({"calls.gilt":contract}).to_string(),
    )
    .unwrap();
    for (mode, source, failure) in [
        ("inline", reviewed.to_owned(), None),
        (
            "modular",
            reviewed.to_owned(),
            Some("contract-insufficient"),
        ),
        (
            "inline",
            reviewed.replace("<= 1", "== 0"),
            Some("contract-changed"),
        ),
        (
            "modular",
            reviewed.replace("<= 1", "== 0"),
            Some("contract-changed"),
        ),
    ] {
        let source = gilt::syntax::format(&source).unwrap();
        std::fs::write(&file, &source).unwrap();
        let mut client = Client::open(Command::new(env!("CARGO_BIN_EXE_gilt")));
        client.send(json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}));
        assert_eq!(client.receive()["params"]["diagnostics"], json!([]));
        client.send(json!({"method":"gilt/verify","id":1,"params":{"textDocument":{"uri":uri,"version":1},"proofMode":mode}}));
        let result = &client.receive()["result"];
        assert_eq!(result["protection"], "project", "{result}");
        assert_eq!(result["report"]["diagnostics"][0]["code"].as_str(), failure);
        let args = result["replay"]["argv"].as_array().unwrap();
        let cli = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .args(args[1..].iter().map(|arg| arg.as_str().unwrap()))
            .output()
            .unwrap();
        let report: Value = serde_json::from_slice(&cli.stdout).unwrap();
        assert_eq!(
            cli.status.code(),
            Some(i32::from(failure.is_some())),
            "{report}"
        );
        let expected = match mode {
            "modular" => json!(["gilt", "verify", file, "--json", "--modular"]),
            _ => json!(["gilt", "verify", file, "--json"]),
        };
        assert_eq!(result["replay"]["argv"], expected);
        if let Some(code) = failure {
            assert!(
                report["results"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|row| row["diagnostic"]["code"] == code),
                "{report}"
            );
        }
    }
}

#[test]
#[ignore = "requires Z3"]
fn editing_an_import_invalidates_a_document_result() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("client.gilt");
    let provider = dir.path().join("provider.gilt");
    std::fs::write(&file, SOURCE).unwrap();
    std::fs::write(&provider, "fn increment(x:u8)->u8 {x}").unwrap();
    std::fs::write(
        dir.path().join("modules.json"),
        r#"[{"file":"provider.gilt"},{"file":"client.gilt","imports":[0]}]"#,
    )
    .unwrap();
    let uri = format!("file://{}", file.display());
    let mut client = Client::open(Command::new(env!("CARGO_BIN_EXE_gilt")));
    client.send(json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":SOURCE}}}));
    assert_eq!(client.receive()["params"]["diagnostics"], json!([]));
    client.send(
        json!({"method":"gilt/verify","id":1,"params":{"textDocument":{"uri":uri,"version":1}}}),
    );
    let result = &client.receive()["result"];
    assert_eq!(result["scope"], "document");
    assert_eq!(result["status"], "proved");
    client.send(json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":format!("file://{}",provider.display()),"version":2,"text":"fn increment(x:bool)->bool {x}"}}}));
    let update = client.receive();
    assert_eq!(update["method"], "gilt/verificationInvalidated");
    assert_eq!(update["params"]["textDocument"], result["textDocument"]);
    assert_eq!(client.receive()["params"]["diagnostics"], json!([]));
}

struct Client {
    child: Child,
    messages: Receiver<Value>,
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Client {
    fn open(mut command: Command) -> Self {
        let mut child = command
            .arg("lsp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let (sender, messages) = channel();
        thread::spawn(move || {
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).unwrap() == 0 {
                    break;
                }
                let len = header
                    .trim()
                    .strip_prefix("Content-Length: ")
                    .unwrap()
                    .parse()
                    .unwrap();
                reader.read_line(&mut String::new()).unwrap();
                let mut body = vec![0; len];
                reader.read_exact(&mut body).unwrap();
                if sender.send(serde_json::from_slice(&body).unwrap()).is_err() {
                    break;
                }
            }
        });
        let mut client = Self { child, messages };
        client.send(json!({"id":0,"method":"initialize","params":{}}));
        let init = client.receive();
        assert_eq!(init["id"], 0);
        assert_eq!(
            init["result"]["capabilities"]["experimental"]["giltVerify"],
            true
        );
        client.send(json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":URI,"version":1,"text":SOURCE}}}));
        assert_eq!(client.receive()["params"]["diagnostics"], json!([]));
        client
    }

    fn send(&mut self, mut message: Value) {
        message["jsonrpc"] = json!("2.0");
        let body = message.to_string();
        write!(
            self.child.stdin.as_mut().unwrap(),
            "Content-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    }

    fn receive(&self) -> Value {
        self.messages.recv_timeout(Duration::from_secs(3)).unwrap()
    }

    fn verify(&mut self, id: i64, version: i64) {
        self.send(json!({"method":"gilt/verify","id":id,"params":{"textDocument":{"uri":URI,"version":version}}}));
    }

    fn change(&mut self, version: i64, text: &str) -> Value {
        self.send(json!({"method":"textDocument/didChange","params":{"textDocument":{"uri":URI,"version":version},"contentChanges":[{"text":text}]}}));
        let publication = self.receive();
        assert_eq!(publication["params"]["version"], version);
        publication
    }
}

#[test]
fn repeated_join_marks_the_second_handle_until_repaired() {
    let mut client = Client::open(Command::new(env!("CARGO_BIN_EXE_gilt")));
    let source = "program { scope { spawn h(x = 1) { return x; } let n = join(h);\n\
                  let m = join(h); } }";
    let publication = client.change(2, source);
    let diagnostics = publication["params"]["diagnostics"].as_array().unwrap();
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0]["code"], "runtime");
    assert_eq!(diagnostics[0]["message"], "task handle already joined");
    assert_eq!(
        diagnostics[0]["range"],
        json!({"start":{"line":1,"character":13},"end":{"line":1,"character":14}})
    );
    let repaired = client.change(3, &source.replace("let m = join(h);", "print(n);"));
    assert_eq!(repaired["params"]["diagnostics"], json!([]));
}

fn replay(source: &str, mode: &str) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("saved example.gilt");
    std::fs::write(&path, source).unwrap();
    let uri = format!("file://{}", path.display()).replace(' ', "%20");
    let mut client = Client::open(Command::new(env!("CARGO_BIN_EXE_gilt")));
    client.send(json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}));
    assert_eq!(client.receive()["params"]["diagnostics"], json!([]));
    client.send(json!({"method":"gilt/verify","id":1,"params":{"textDocument":{"uri":uri,"version":1},"proofMode":mode}}));
    let result = client.receive()["result"].take();
    assert_eq!(result["replay"]["saved"], true, "{result}");
    let args = result["replay"]["argv"].as_array().unwrap();
    assert_eq!(args[0], "gilt");
    assert_eq!(args[1], "prove");
    assert_eq!(args[2], path.to_str().unwrap());
    let cli = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .args(args[1..].iter().map(|arg| arg.as_str().unwrap()))
        .output()
        .unwrap();
    assert_eq!(cli.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&cli.stdout).unwrap();
    assert_eq!(report["proof_mode"], mode);
    assert_eq!(report["diagnostics"], result["report"]["diagnostics"]);
    assert_eq!(result["diagnostics"][0]["uri"], uri);
    std::fs::write(&path, " ".repeat(source.len())).unwrap();
    client.send(json!({"method":"gilt/verify","id":2,"params":{"textDocument":{"uri":uri,"version":1},"proofMode":mode}}));
    let unsaved = client.receive();
    let replay = &unsaved["result"]["replay"];
    assert_eq!(replay["saved"], false);
    assert!(replay.get("argv").is_none());
    assert!(replay["message"].as_str().unwrap().contains("file on disk"));
    result
}

#[test]
#[ignore = "requires Z3"]
fn replays_maximum_input_without_rounding_in_editor_clients() {
    let result = replay("fn next(x:u64)->u64 ensures result > x; {x + 1}", "inline");
    let failure = &result["diagnostics"][0];
    assert_eq!(failure["expression"], "x + 1");
    assert_eq!(failure["code"], "arithmetic");
    assert_eq!(failure["function"], "next");
    assert_eq!(failure["counterexample"]["x"], "18446744073709551615");
    assert_eq!(
        result["report"]["diagnostics"][0]["counterexample"]["x"],
        u64::MAX
    );
    assert_eq!(
        failure["relatedInformation"][0]["message"],
        "fn next(x:u64)->u64 ensures result > x;"
    );
}

#[test]
#[ignore = "requires Z3"]
fn parenthesized_precondition_failure_links_the_callee_contract() {
    let result = replay(
        "fn f(x:bool)->bool requires x; {x}\nfn g()->bool{((f(false)))}",
        "inline",
    );
    let failure = &result["diagnostics"][0];
    assert_eq!(failure["code"], "precondition");
    assert_eq!(failure["expression"], "((f(false)))");
    assert_eq!(
        failure["relatedInformation"][0]["message"],
        "fn f(x:bool)->bool requires x;"
    );
}

#[test]
#[ignore = "requires Z3"]
fn insufficient_contract_links_the_callee_without_inventing_inputs() {
    let result = replay(
        "fn leaf()->u8 ensures result <= 1; {0}\nfn caller()->u8 ensures result == 0; {leaf()}",
        "modular",
    );
    let failure = &result["diagnostics"][0];
    assert_eq!(failure["code"], "contract-insufficient");
    assert_eq!(failure["expression"], "leaf()");
    assert!(failure.get("counterexample").is_none());
    assert_eq!(
        failure["relatedInformation"][0]["message"],
        "fn leaf()->u8 ensures result <= 1;"
    );
    assert_eq!(
        failure["relatedInformation"][0]["location"]["range"]["start"]["line"],
        0
    );
    assert_eq!(failure["range"]["start"]["line"], 1);
}

#[test]
#[ignore = "requires Z3"]
fn verifies_only_the_requested_open_revision() {
    let mut client = Client::open(Command::new(env!("CARGO_BIN_EXE_gilt")));
    client.verify(1, 1);
    let reply = client.receive();
    assert_eq!(reply["result"]["status"], "proved", "{reply}");
    assert_eq!(reply["result"]["scope"], "document");
    assert_eq!(reply["result"]["protection"], "unprotected");
    assert_eq!(reply["result"]["proofMode"], "inline");
    assert_eq!(
        reply["result"]["textDocument"],
        json!({"uri":URI,"version":1})
    );
    client.verify(2, 0);
    assert_eq!(client.receive()["error"]["code"], -32801);
    let update = client.change(2, include_str!("../examples/broken.gilt"));
    assert_eq!(update["params"]["diagnostics"], json!([]));
    client.send(json!({"method":"gilt/verify","id":3,"params":{"textDocument":{"uri":URI,"version":2},"proofMode":"modular"}}));
    let failure = client.receive();
    assert_eq!(failure["result"]["proofMode"], "modular");
    assert_eq!(failure["result"]["status"], "failed");
    assert_eq!(
        failure["result"]["report"]["diagnostics"][0]["counterexample"]["x"],
        255
    );
}

#[test]
fn distinguishes_missing_solver_invalid_source_and_unsupported_dialect() {
    let mut command = Command::new(env!("CARGO_BIN_EXE_gilt"));
    command.env("GILT_Z3", "/missing/gilt-test-solver");
    let mut client = Client::open(command);
    client.verify(1, 1);
    let blocked = client.receive();
    assert_eq!(blocked["result"]["status"], "blocked");
    assert_eq!(
        blocked["result"]["report"]["diagnostics"][0]["code"],
        "solver"
    );
    let update = client.change(2, "fn invalid()->bool { missing }");
    assert_eq!(update["params"]["diagnostics"][0]["severity"], 1);
    client.verify(2, 2);
    assert_eq!(client.receive()["result"]["status"], "blocked");
    client.change(3, "program { }");
    client.verify(3, 3);
    assert_eq!(client.receive()["result"]["status"], "unsupported");
    client.change(4, "test trivial { true }");
    client.verify(4, 4);
    assert_eq!(client.receive()["result"]["status"], "checked");
}

#[cfg(target_os = "linux")]
#[test]
fn unknown_is_incomplete_even_if_a_solver_wrapper_leaves_a_pipe_open() {
    use std::{fs, os::unix::fs::PermissionsExt};
    let dir = tempfile::tempdir().unwrap();
    let solver = dir.path().join("solver");
    fs::write(&solver, "#!/bin/sh\nif [ \"$1\" = -version ]; then echo 'Z3 version test'; exit; fi\ncat >/dev/null\nsleep 10 &\necho sat\necho unknown\n").unwrap();
    fs::set_permissions(&solver, fs::Permissions::from_mode(0o700)).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_gilt"));
    command.env("GILT_Z3", solver);
    let mut client = Client::open(command);
    client.verify(1, 1);
    let reply = client.receive();
    assert_eq!(reply["result"]["status"], "incomplete", "{reply}");
    assert_eq!(
        reply["result"]["report"]["functions"][0]["counterexample_query"],
        "unknown"
    );
}

#[cfg(target_os = "linux")]
fn delayed_solver(dir: &std::path::Path) -> (Client, impl Fn() -> std::path::PathBuf + use<>) {
    use std::{fs, os::unix::fs::PermissionsExt, time::Instant};
    let solver = dir.join("solver");
    let pid = dir.join("pid");
    fs::write(
        &solver,
        "#!/bin/sh\necho $$ > \"$PID_FILE\"\nexec sleep 30\n",
    )
    .unwrap();
    fs::set_permissions(&solver, fs::Permissions::from_mode(0o700)).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_gilt"));
    command.env("GILT_Z3", solver).env("PID_FILE", &pid);
    let client = Client::open(command);
    assert!(!pid.exists());
    let wait = move || {
        let start = Instant::now();
        let child = loop {
            if let Ok(text) = fs::read_to_string(&pid)
                && let Ok(n) = text.trim().parse::<u32>()
            {
                break std::path::PathBuf::from(format!("/proc/{n}"));
            }
            assert!(start.elapsed() < Duration::from_secs(3));
            thread::sleep(Duration::from_millis(10));
        };
        fs::remove_file(&pid).unwrap();
        assert!(child.exists());
        child
    };
    (client, wait)
}

#[cfg(target_os = "linux")]
#[test]
fn replacing_trusted_inputs_and_closing_a_workspace_stop_project_solvers() {
    use std::fs;
    let (dir, uri, source) = project();
    let (mut client, wait) = delayed_solver(dir.path());
    client.send(json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}));
    assert_eq!(client.receive()["params"]["diagnostics"], json!([]));
    for (id, name) in ["contracts.json", "expected.gilt", "gilt.json", ""]
        .into_iter()
        .enumerate()
    {
        client.send(json!({"method":"gilt/verify","id":id+1,"params":{"textDocument":{"uri":uri,"version":1}}}));
        let child = wait();
        if name.is_empty() {
            client.send(json!({"method":"workspace/didChangeWorkspaceFolders","params":{"event":{"removed":[{"uri":format!("file://{}",dir.path().display()),"name":"test"}],"added":[]}}}));
        } else {
            let path = dir.path().join(name);
            let replacement = dir.path().join("replacement");
            fs::write(&replacement, fs::read_to_string(&path).unwrap() + "\n").unwrap();
            fs::rename(replacement, path).unwrap();
        }
        let reply = client.receive();
        assert_eq!(reply["id"], id + 1);
        assert_eq!(reply["error"]["code"], -32801, "{reply}");
        assert!(!child.exists());
    }
}

#[cfg(target_os = "linux")]
#[test]
fn opening_a_second_uri_for_the_document_stops_its_solver() {
    let dir = tempfile::tempdir().unwrap();
    let (mut client, wait) = delayed_solver(dir.path());
    client.verify(1, 1);
    let child = wait();
    let other = "file:///unsaved%2Eproof";
    client.send(json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":other,"version":1,"text":SOURCE}}}));
    assert_eq!(client.receive()["params"]["uri"], other);
    assert!(child.exists());

    let alias = "file://localhost/unsaved%2Egilt";
    client.send(json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":alias,"version":1,"text":SOURCE}}}));
    let reply = client.receive();
    assert_eq!(reply["id"], 1, "{reply}");
    assert_eq!(reply["error"]["code"], -32801, "{reply}");
    assert!(!child.exists());
}

#[cfg(target_os = "linux")]
#[test]
fn navigation_continues_and_edits_cancel_the_solver() {
    let dir = tempfile::tempdir().unwrap();
    let (mut client, wait) = delayed_solver(dir.path());
    for id in 1..=3 {
        client.verify(id, id.min(2));
        let child = wait();
        client.send(json!({"method":"textDocument/definition","id":9,"params":{"textDocument":{"uri":URI},"position":{"line":0,"character":4}}}));
        assert_eq!(client.receive()["result"]["uri"], URI);
        match id {
            1 => client.send(json!({"method":"textDocument/didChange","params":{"textDocument":{"uri":URI,"version":2},"contentChanges":[{"text":SOURCE.replace("{x}","{0}")}]}})),
            2 => client.send(json!({"method":"$/cancelRequest","params":{"id":2}})),
            _ => client.send(json!({"method":"shutdown","id":10})),
        }
        let reply = client.receive();
        assert_eq!(reply["id"], id);
        assert_eq!(
            reply["error"]["code"],
            if id == 1 { -32801 } else { -32800 }
        );
        assert!(!child.exists());
        if id == 1 {
            assert_eq!(client.receive()["params"]["version"], 2);
        }
    }
    assert_eq!(client.receive()["id"], 10);
    client.send(json!({"method":"exit"}));
    assert!(client.child.wait().unwrap().success());
}
