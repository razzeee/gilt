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
    let update = client.change(2, include_str!("../examples/broken.proof"));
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
#[test]
fn navigation_continues_and_edits_cancel_the_solver() {
    use std::{fs, os::unix::fs::PermissionsExt, time::Instant};
    let dir = tempfile::tempdir().unwrap();
    let solver = dir.path().join("solver");
    let pid = dir.path().join("pid");
    fs::write(
        &solver,
        "#!/bin/sh\necho $$ > \"$PID_FILE\"\nexec sleep 30\n",
    )
    .unwrap();
    fs::set_permissions(&solver, fs::Permissions::from_mode(0o700)).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_gilt"));
    command.env("GILT_Z3", solver).env("PID_FILE", &pid);
    let mut client = Client::open(command);
    assert!(!pid.exists());
    for id in 1..=3 {
        client.verify(id, id.min(2));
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
