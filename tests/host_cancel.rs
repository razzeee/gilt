use std::{
    fs,
    io::{BufRead, BufReader, ErrorKind, Write},
    net::TcpListener,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const PROGRAM: &str = "program {
    import std.v1.clock;
    import std.v1.http;
    budget(2);
    buffer data[1,1] { buffer out[1,1] {
        out[0]=42;
        let end=clock.deadline_ns(3000000000);
        scope(end) {
            http.get h(1,move(data),1,256,500,end);
            cancel(h);
            let pending=poll(h);
            assert(pending==3);
            let result=join(h,out);
            assert(result==3);
        }
        print(out[0]);
    } else { assert(0); } } else { assert(0); }
}";

#[test]
fn unobserved_get_errors_cancel_pending_work() {
    for (connect, reason, outcome, join) in [
        (0, "HTTP request timed out", "expired", ""),
        (500, "HTTP request failed", "failed", ""),
        (
            500,
            "HTTP request failed",
            "failed",
            "let value=join(other);",
        ),
    ] {
        let source = format!(
            "program {{
            import std.v1.clock; import std.v1.http;
            budget(1); buffer data[1,1] {{
                let end=clock.deadline_ns(3000000000);
                scope {{
                    http.get h(1,move(data),1,256,{connect},end);
                    spawn other(x=1) {{ assert(0); return x; }}
                    spawn pending(x=2) {{ return x; }}
                    {join}
                }}
            }} else {{ assert(0); }}
        }}"
        );
        let dir = tempfile::tempdir().unwrap();
        let c = dir.path().join("app.c");
        let app = dir.path().join("app");
        let emitted = gilt::runtime::emit(&source).unwrap();
        for workers in [1, 2] {
            fs::write(
                &c,
                format!("#define GILT_TASK_WORKERS {workers}\n{emitted}"),
            )
            .unwrap();
            gilt::native::compile_runtime(&c, &app, &dir.path().join("log")).unwrap();
            let result = Command::new(&app).arg("invalid").output().unwrap();
            assert_eq!(result.status.code(), Some(2));
            assert_eq!(
                String::from_utf8(result.stderr).unwrap(),
                format!(
                    "gilt: {reason}\ntask 0: {outcome}\ntask 1: cancelled\ntask 2: cancelled\n"
                )
            );
        }
    }
}

#[test]
fn ready_get_failure_precedes_a_later_sibling_failure() {
    let handle = "let status=join(h,out); assert(status==5);";
    let dispatch = "let value=join(other);";
    for (observe, join, reason, sibling) in [
        ("", "", "HTTP request failed", "cancelled"),
        ("", dispatch, "HTTP request failed", "cancelled"),
        (handle, "", "assertion failed: assert(0)", "failed"),
        (handle, dispatch, "assertion failed: assert(0)", "failed"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let source = format!(
            "program {{
            import std.v1.clock; import std.v1.http;
            budget(2); buffer data[1,1] {{ buffer out[1,1] {{
                let end=clock.deadline_ns(3000000000);
                scope {{
                    http.get h(1,move(data),1,256,500,end);
                    let ready=poll(h); assert(ready==2);
                    {observe}
                    spawn other(x=1) {{ assert(0); return x; }}
                    {join}
                }}
            }} else {{ assert(0); }} }} else {{ assert(0); }}
        }}"
        );
        fs::write(
            dir.path().join("app.c"),
            gilt::runtime::emit(&source).unwrap(),
        )
        .unwrap();
        assert!(
            Command::new("gcc")
                .current_dir(dir.path())
                .args(["app.c", "-DGILT_TASK_TRACE=64", "-pthread", "-lcurl"])
                .status()
                .unwrap()
                .success()
        );
        let output = Command::new(dir.path().join("a.out"))
            .current_dir(dir.path())
            .arg("X")
            .env("GILT_TASK_RECORD", sibling)
            .env("GILT_TASK_HTTP", "0f0a")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            format!("gilt: {reason}\ntask 0: failed\ntask 1: {sibling}\n")
        );
    }
}

#[test]
fn scoped_http_trace_replays_completions_without_live_io() {
    let source = "program {
        import std.v1.clock; import std.v1.http;
        budget(3);
        buffer a[1,1] { buffer b[1,1] { buffer out[1,1] {
            let end=clock.deadline_ns(3000000000);
            scope {
                http.get left(1,move(a),1,256,500,end);
                http.get right(2,move(b),1,256,500,end);
                let ready=poll(right); assert(ready==2);
                cancel(left);
                let good=join(right,out); assert(good==1); assert(out[0]==88);
                let stopped=join(left,out); assert(stopped==3);
            }
            print(out[0]);
        } else { assert(0); } } else { assert(0); } } else { assert(0); }
    }";
    let dir = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    for (name, program) in [
        ("cancel", source.to_string()),
        (
            "timeout",
            source
                .replace("cancel(left);", "")
                .replace("stopped==3", "stopped==6"),
        ),
    ] {
        fs::write(
            dir.path().join("app.c"),
            gilt::runtime::emit(&program).unwrap(),
        )
        .unwrap();
        assert!(
            Command::new("gcc")
                .current_dir(dir.path())
                .args([
                    "app.c",
                    "-DGILT_TASK_TRACE=64",
                    "-DGILT_IO_TRANSFERS=2",
                    "-DGILT_IO_ALLOCATIONS=2",
                    "-pthread",
                    "-lcurl"
                ])
                .status()
                .unwrap()
                .success()
        );
        let run = |mode: &str, script: Option<&str>| {
            let mut command = Command::new(dir.path().join("a.out"));
            command
                .current_dir(dir.path())
                .args([url.as_str(), "X"])
                .env(mode, name);
            if let Some(script) = script {
                command.env("GILT_TASK_HTTP", script);
            }
            command.output().unwrap()
        };
        for mode in ["GILT_TASK_RECORD", "GILT_TASK_REPLAY"] {
            let rejected = run(mode, None);
            assert_eq!(rejected.status.code(), Some(3));
            assert_eq!(
                rejected.stderr,
                b"gilt: task tracing does not support std.v1.http\n"
            );
            assert!(!dir.path().join(name).exists());
        }
        let script = if name == "cancel" {
            "1s1a0a"
        } else {
            "1s0t1a0a"
        };
        let record = run("GILT_TASK_RECORD", Some(script));
        assert!(record.status.success(), "{record:?}");
        assert_eq!(record.stdout, b"88\n");
        let trace = fs::read_to_string(dir.path().join(name)).unwrap();
        assert!(!trace.contains('X') && !trace.contains(&url));
        assert!(trace.contains(if name == "cancel" {
            "cancelled 0"
        } else {
            "expired 0"
        }));
        assert!(trace.contains("ack 1") && trace.contains("ack 0"));
        let replay = run("GILT_TASK_REPLAY", Some(script));
        assert!(
            replay.status.success() && replay.stdout.is_empty(),
            "{replay:?}"
        );
        for changed in ["1f1a0a", "1s0a1a"] {
            let mismatch = run("GILT_TASK_REPLAY", Some(changed));
            assert_eq!(mismatch.status.code(), Some(3));
            assert!(
                String::from_utf8_lossy(&mismatch.stderr).contains("diverged at event"),
                "{mismatch:?}"
            );
        }
        assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    }
}

#[test]
fn scoped_get_moves_storage_and_never_publishes_after_cancel() {
    let program = gilt::runtime::compile(PROGRAM, false, None).unwrap();
    assert!(program.required_services.contains(&"http"));
    let dir = tempfile::tempdir().unwrap();
    let c = dir.path().join("app.c");
    let app = dir.path().join("app");
    fs::write(&c, program.code).unwrap();
    gilt::native::compile_runtime(&c, &app, &dir.path().join("log")).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let result = Command::new(app)
        .arg(format!("http://{}/", listener.local_addr().unwrap()))
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"42\n");
    let bad = PROGRAM.replace("cancel(h);", "data[0]=1;");
    let error = gilt::runtime::emit(&bad).unwrap_err();
    assert_eq!(&bad[error.start..error.end], "data");
    assert!(error.message.contains("moved"));
}

#[test]
fn cancelled_get_keeps_its_buffer_and_slot_until_host_acknowledgement() {
    let source = format!(
        "#define GILT_TASKS\n#define GILT_MONOTONIC_CLOCK\n#define GILT_STREAM_HTTP\n\
         #define GILT_IO_ALLOCATIONS 2\n\
         {}\n{}\n{}",
        include_str!("fixtures/host_cancel.c"),
        include_str!("../src/runtime.c").replace(
            "int main(",
            &format!(
                "{}\n{}\nint main(",
                include_str!("../src/runtime/http.c"),
                include_str!("fixtures/host_failure.c")
            )
        ),
        include_str!("fixtures/host_cancel_body.c")
    );
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.c"), source).unwrap();
    for (workers, transfers, scenarios) in [
        (1, 1, &["join", "complete", "drain"][..]),
        (1, 2, &["queued"]),
        (2, 1, &["fail", "stalled"]),
    ] {
        assert!(
            Command::new("gcc")
                .current_dir(dir.path())
                .arg(format!("-DGILT_TASK_WORKERS={workers}"))
                .arg(format!("-DGILT_IO_TRANSFERS={transfers}"))
                .args(["app.c", "-pthread", "-lcurl"])
                .status()
                .unwrap()
                .success()
        );
        for scenario in scenarios {
            exercise(dir.path(), scenario);
        }
    }
}

fn exercise(dir: &std::path::Path, scenario: &str) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let child = Command::new(dir.join("a.out"))
        .arg(format!("http://{}/", listener.local_addr().unwrap()))
        .arg(scenario)
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let start = Instant::now();
    let mut socket = loop {
        match listener.accept() {
            Ok((socket, _)) => break socket,
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(e) => panic!("{e}"),
        }
    };
    socket
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let mut lines = BufReader::new(&socket).lines();
    assert_eq!(lines.next().unwrap().unwrap(), "GET / HTTP/1.1");
    while !lines.next().unwrap().unwrap().is_empty() {}
    write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\nX").unwrap();
    let output = child.wait_with_output().unwrap();
    if matches!(scenario, "fail" | "stalled") {
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        let workers = output
            .stderr
            .strip_prefix(b"gilt: worker failure\ntask 0: cancelled\n")
            .unwrap();
        assert!(matches!(
            workers,
            b"task 1: failed\ntask 2: cancelled\n" | b"task 1: cancelled\ntask 2: failed\n"
        ));
    } else {
        assert!(output.status.success(), "{output:?}");
    }
    assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
}
