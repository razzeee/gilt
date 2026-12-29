use gilt::engine::{self, Env, Value};
use std::{fs, process::Command};

fn policy(body: &str) -> String {
    format!("fn fresh(now: u64) -> bool ensures result == (now < 20000000043); {{ {body} }}")
}

fn scripted(body: &str) -> std::process::Output {
    run_with_clock(body, "")
}

fn run_with_clock(body: &str, unavailable: &str) -> std::process::Output {
    let dir = compile_with_clock(body);
    Command::new(dir.path().join("app"))
        .env("UNAVAILABLE_CLOCK", unavailable)
        .output()
        .unwrap()
}

fn compile_with_clock(body: &str) -> tempfile::TempDir {
    let source = format!("program {{ import std.v1.clock; import std.v1.output; {body} }}");
    let program = gilt::runtime::compile(&source, false, None).unwrap();
    assert_eq!(program.imports, ["std.v1.clock", "std.v1.output"]);
    assert_eq!(program.required_services, ["clock", "stdout"]);
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.c"), program.code).unwrap();
    fs::write(
        dir.path().join("clock.c"),
        r#"#include <time.h>
#include <stdlib.h>
int scripted_time(clockid_t id, struct timespec *out) {
    static int wall, tick;
    char missing=*getenv("UNAVAILABLE_CLOCK");
    if(missing=='o') {
        *out=(struct timespec){18446744073,709551616};
        return 0;
    }
    if(missing=='i') {
        *out=(struct timespec){0,1000000000};
        return 0;
    }
    if(missing=='t' && id==CLOCK_MONOTONIC) {
        *out=(struct timespec){0,tick++};
        return 0;
    }
    if((missing=='w' && id==CLOCK_REALTIME) || (missing=='m' && id==CLOCK_MONOTONIC)) return -1;
    static const struct timespec dates[]={{0,0},{20,42},{10,1}};
    static const struct timespec ticks[]={{0,0},{1,999999999},{2,0},{2,2},{2,3}};
    if(id==CLOCK_REALTIME && wall<3) *out=dates[wall++];
    else if(id==CLOCK_MONOTONIC && tick<5) *out=ticks[tick++];
    else return -1;
    return 0;
}"#,
    )
    .unwrap();
    assert!(
        Command::new("gcc")
            .current_dir(dir.path())
            .args([
                "app.c",
                "clock.c",
                "-Dclock_gettime=scripted_time",
                "-o",
                "app"
            ])
            .status()
            .unwrap()
            .success()
    );
    dir
}

#[cfg(target_os = "linux")]
fn fail_with_full_pipe(body: &str, stderr: bool) {
    let dir = compile_with_clock(body);
    let mut command = Command::new(dir.path().join("app"));
    command.env("UNAVAILABLE_CLOCK", "ticks");
    check_full_pipe(command, stderr, 2);
}

#[cfg(target_os = "linux")]
fn check_full_pipe(mut command: Command, stderr: bool, status: i32) {
    use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
    use std::{io::Write, process::Stdio, time::Duration};
    use wait_timeout::ChildExt;

    let (_reader, mut writer) = std::io::pipe().unwrap();
    let flags = fcntl_getfl(&writer).unwrap();
    fcntl_setfl(&writer, flags | OFlags::NONBLOCK).unwrap();
    loop {
        match writer.write(&[0; 4096]) {
            Ok(_) => continue,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
            Err(e) => panic!("{e}"),
        }
    }
    fcntl_setfl(&writer, flags).unwrap();
    if stderr {
        command.stderr(writer.try_clone().unwrap());
    } else {
        command
            .stdout(writer.try_clone().unwrap())
            .stderr(Stdio::piped());
    }
    let mut child = command.spawn().unwrap();
    if child
        .wait_timeout(Duration::from_secs(3))
        .unwrap()
        .is_none()
    {
        child.kill().unwrap();
        child.wait().unwrap();
        panic!("runtime blocked on a full pipe");
    }
    let result = child.wait_with_output().unwrap();
    assert_eq!(result.status.code(), Some(status));
    assert_eq!(fcntl_getfl(&writer).unwrap(), flags);
    if !stderr {
        assert_eq!(
            result.stderr,
            b"gilt: deadline expired\ntask 0: cancelled\n"
        );
    }
}

#[test]
fn task_trace_classifies_index_failures_without_recording_arguments() {
    for access in [
        "output.print(a[i]);",
        "slice s=a[0,1] { output.print(s[i]); }",
    ] {
        let dir = compile_with_clock(&format!(
            "let end=clock.deadline_ns(100); scope(end) {{}} bytes a[2]; let i=arg(1); {access}"
        ));
        build_trace(&dir, 64);
        for mode in ["GILT_TASK_RECORD", "GILT_TASK_REPLAY"] {
            let result = traced(&dir, mode, "ticks").arg("987654").output().unwrap();
            assert_eq!(result.status.code(), Some(2), "{result:?}");
            assert!(String::from_utf8_lossy(&result.stderr).contains("arg(1)=987654"));
            let events = fs::read_to_string(dir.path().join("events")).unwrap();
            assert!(
                events.ends_with("failure index out of range\ncomplete\n"),
                "{events}"
            );
            assert!(!events.contains("987654"));
        }
    }
}

#[test]
fn task_trace_keeps_range_inputs_in_the_diagnostic_only() {
    let dir = compile_with_clock(
        "let end=clock.deadline_ns(100); scope(end) {}
         bytes a[2]; let i=arg(1); slice s=a[i,1] { output.print(s[0]); }",
    );
    build_trace(&dir, 64);
    for mode in ["GILT_TASK_RECORD", "GILT_TASK_REPLAY"] {
        let result = traced(&dir, mode, "ticks").arg("987654").output().unwrap();
        assert_eq!(result.status.code(), Some(2), "{result:?}");
        assert!(String::from_utf8_lossy(&result.stderr).contains("arg(1)=987654"));
        let events = fs::read_to_string(dir.path().join("events")).unwrap();
        assert!(
            events.ends_with("failure slice outside buffer\ncomplete\n"),
            "{events}"
        );
        assert!(!events.contains("987654"));
    }
}

#[cfg(target_os = "linux")]
#[test]
fn full_stderr_preserves_timed_trace_and_divergence_status() {
    let dir = compile_with_clock(
        "let end = clock.deadline_ns(100);
         scope(end) {
             spawn bad(x = 0) { assert(x); return x; }
             spawn sibling(x = 1) { return x; }
         }
         output.print(1);",
    );
    build_trace(&dir, 64);
    let path = dir.path().join("events");
    let events = "tick 0\nstdout 0\ntick 1\ndeadline 101\ntick 2\nspawn 0\nspawn 1\ntick 3\nrun 0\nfailed 0\ncancelled 1\nfailure assertion failed\ncomplete\n";
    fs::write(&path, events.replace("run 0", "run 1")).unwrap();
    check_full_pipe(traced(&dir, "GILT_TASK_REPLAY", "m"), true, 3);
    fs::remove_file(&path).unwrap();
    check_full_pipe(traced(&dir, "GILT_TASK_RECORD", "ticks"), true, 2);
    assert_eq!(fs::read_to_string(path).unwrap(), events);
}

#[cfg(target_os = "linux")]
#[test]
fn timed_child_failure_exits_with_full_stderr() {
    fail_with_full_pipe(
        "let end = clock.deadline_ns(100);
         scope(end) {
             spawn bad(x = 0) { assert(x); return x; }
             spawn sibling(x = 1) { return x; }
         }
         output.print(1);",
        true,
    );
}

#[cfg(target_os = "linux")]
#[test]
fn inner_expiry_exits_with_buffered_output_and_full_stdout() {
    fail_with_full_pipe(
        "output.print(1);
         let end = clock.deadline_ns(100);
         let short = clock.deadline_ns(1);
         scope(end) {
             spawn outer(x = 1) { return x; }
             scope(short) { spawn inner(x = 1) { return x; } }
         }",
        false,
    );
}

#[test]
fn tracing_rejects_live_io_before_any_program_effect() {
    use std::io::Seek;

    for (body, unsupported) in [
        (
            "import std.v1.stream; print(42); bytes b[1]; let r=stream.read(b,0,1);",
            "std.v1.stream",
        ),
        ("print(42); lines(1) { emit; }", "file input"),
        (
            "print(42); document(1) { json { json_emit; } }",
            "file input",
        ),
        (
            "print(42); record Item { n: u8 } budget(1); list<Item> a[1] { read_lists(a) {} else {} }",
            "list exchange",
        ),
        (
            "print(42); record Item { n: u8 } budget(1); list<Item> a[1] { write_lists(a); }",
            "list exchange",
        ),
    ] {
        for scope in ["", "scope { spawn h(x = 1) { return x; } }"] {
            let dir = tempfile::tempdir().unwrap();
            let code = gilt::runtime::emit(&format!("program {{ {body} {scope} }}")).unwrap();
            fs::write(dir.path().join("app.c"), code).unwrap();
            assert!(
                Command::new("gcc")
                    .current_dir(dir.path())
                    .args(["-DGILT_TASK_TRACE=64", "app.c"])
                    .status()
                    .unwrap()
                    .success()
            );
            let input = dir.path().join("input");
            let mut frame = b"GL1:Item{n:1}\n".to_vec();
            frame.extend(1u64.to_le_bytes());
            frame.extend(0u64.to_le_bytes());
            fs::write(&input, frame).unwrap();
            let events = dir.path().join("events");
            for (mode, script) in [
                ("GILT_TASK_RECORD", None),
                ("GILT_TASK_REPLAY", None),
                ("GILT_TASK_REPLAY", Some("number 0\nbyte 0\ncomplete\n")),
            ] {
                if let Some(script) = script {
                    fs::write(&events, script).unwrap();
                }
                let mut stdin = fs::File::open(&input).unwrap();
                let mut command = Command::new(dir.path().join("a.out"));
                command
                    .current_dir(dir.path())
                    .env(mode, "events")
                    .stdin(stdin.try_clone().unwrap());
                let result = command.output().unwrap();
                assert_eq!(result.status.code(), Some(3));
                assert_eq!(
                    String::from_utf8_lossy(&result.stderr),
                    format!("gilt: task tracing does not support {unsupported}\n")
                );
                assert!(result.stdout.is_empty());
                #[cfg(target_os = "linux")]
                check_full_pipe(command, true, 3);
                assert_eq!(stdin.stream_position().unwrap(), 0);
                assert_eq!(events.exists(), script.is_some());
            }
        }
    }
}

fn build_trace(dir: &tempfile::TempDir, capacity: usize) {
    assert!(
        Command::new("gcc")
            .current_dir(dir.path())
            .args([
                "app.c",
                "clock.c",
                "-Dclock_gettime=scripted_time",
                &format!("-DGILT_TASK_TRACE={capacity}"),
                "-o",
                "trace"
            ])
            .status()
            .unwrap()
            .success()
    )
}

fn traced(dir: &tempfile::TempDir, mode: &str, clock: &str) -> Command {
    let mut command = Command::new(dir.path().join("trace"));
    command
        .current_dir(dir.path())
        .env("UNAVAILABLE_CLOCK", clock)
        .env(mode, "events");
    command
}

#[test]
fn replay_redacts_malformed_clock_events() {
    let dir = compile_with_clock(
        "let now = clock.monotonic_ns();
         scope { spawn h(x = 1) { return x; } }
         output.print(now);",
    );
    build_trace(&dir, 64);
    for (event, expected, actual) in [
        ("failure 123456", "a recorded failure", "tick"),
        ("private 123456", "invalid event", "tick"),
        ("tick 123456private", "invalid event", "tick"),
        ("tick 0123456", "invalid event", "tick"),
        ("tick 18446744073709551616", "invalid event", "tick"),
        ("tick-error 3", "invalid event", "tick-error"),
        ("wall-error 3", "invalid event", "tick"),
        ("stdout 2", "invalid event", "tick"),
        ("number 2", "invalid event", "tick"),
        ("hex 2", "invalid event", "tick"),
        ("byte 2", "invalid event", "tick"),
        ("text 2", "invalid event", "tick"),
        ("flush 2", "invalid event", "tick"),
    ] {
        fs::write(dir.path().join("events"), format!("{event}\ncomplete\n")).unwrap();
        let result = traced(&dir, "GILT_TASK_REPLAY", "m").output().unwrap();
        assert_eq!(result.status.code(), Some(3));
        assert_eq!(
            String::from_utf8_lossy(&result.stderr),
            format!("gilt: task trace diverged at event 1: expected {expected}, got {actual}\n")
        );
        assert!(result.stdout.is_empty());
    }
}

#[test]
fn replay_reports_logical_ids_and_distinguishes_child_failures() {
    let program = |operation: &str| {
        let dir = compile_with_clock(&format!(
            "let now = clock.monotonic_ns();
             scope {{ spawn first(x = 1) {{ return x; }} }}
             scope {{ spawn second(x = 0) {{ {operation} return x; }} }}
             output.print(42);"
        ));
        build_trace(&dir, 64);
        dir
    };
    let dir = program("assert(x);");
    for mode in ["GILT_TASK_RECORD", "GILT_TASK_REPLAY"] {
        let result = traced(&dir, mode, "ticks").output().unwrap();
        assert_eq!(result.status.code(), Some(2));
        assert_eq!(
            result.stderr,
            b"gilt: assertion failed: assert(x)\ntask 1: failed\n"
        );
    }
    let changed = program("assert(1 / x);");
    fs::copy(dir.path().join("events"), changed.path().join("events")).unwrap();
    let result = traced(&changed, "GILT_TASK_REPLAY", "m").output().unwrap();
    assert_eq!(result.status.code(), Some(3));
    assert_eq!(
        String::from_utf8_lossy(&result.stderr),
        "gilt: task trace diverged at event 10: expected a recorded failure, got failure division by zero\n"
    );
}

#[test]
fn replay_preserves_expiry_child_failure_and_invalid_readings() {
    for (duration, clock, terminal, message) in [
        (
            2,
            "ticks",
            "expired 0\nexpired 1",
            "deadline expired\ntask 0: expired\ntask 1: expired",
        ),
        (
            100,
            "ticks",
            "failed 0\ncancelled 1",
            "assertion failed: assert(x)\ntask 0: failed\ntask 1: cancelled",
        ),
        (100, "invalid", "tick-error 1", "invalid clock reading"),
    ] {
        let dir = compile_with_clock(&format!(
            "let end = clock.deadline_ns({duration});
             scope(end) {{
                 spawn bad(x = 0) {{ assert(x); return x; }}
                 spawn sibling(x = 1) {{ return x; }}
             }}
             output.print(42);"
        ));
        build_trace(&dir, 64);
        for (mode, source) in [("GILT_TASK_RECORD", clock), ("GILT_TASK_REPLAY", "m")] {
            let result = traced(&dir, mode, source).output().unwrap();
            assert_eq!(result.status.code(), Some(2));
            assert_eq!(result.stderr, format!("gilt: {message}\n").as_bytes());
            assert!(result.stdout.is_empty());
            let events = fs::read_to_string(dir.path().join("events")).unwrap();
            assert!(
                events.ends_with(&format!(
                    "{terminal}\nfailure {}\ncomplete\n",
                    message.lines().next().unwrap().split(':').next().unwrap()
                )),
                "{events}"
            );
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn closed_reader_fails_in_child_before_scope_cleanup() {
    let prints = "output.print(123456789);".repeat(900);
    let dir = compile_with_clock(&format!(
        "let now=clock.monotonic_ns(); scope {{ spawn writer(x=1) {{ {prints} return x; }} spawn sibling(x=2) {{ return x; }} }}"
    ));
    let c = dir.path().join("app.c");
    fs::write(
        &c,
        format!(
            "#define GILT_TASK_BATCH 1024\n{}",
            fs::read_to_string(&c).unwrap()
        ),
    )
    .unwrap();
    build_trace(&dir, 2048);
    for recording in [false, true] {
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        let mut command = Command::new(dir.path().join("trace"));
        command.env("UNAVAILABLE_CLOCK", "ticks");
        if recording {
            command.env("GILT_TASK_RECORD", dir.path().join("broken.trace"));
        }
        let result = command.stdout(writer).output().unwrap();
        assert_eq!(result.status.code(), Some(2), "{result:?}");
        assert_eq!(
            result.stderr,
            b"gilt: write failed\ntask 0: failed\ntask 1: cancelled\n"
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn recording_cannot_use_the_trace_as_closed_stdout() {
    let dir = compile_with_clock(
        "let now = clock.monotonic_ns();
         scope { spawn h(x = 987654) { output.print(x); return x; } }",
    );
    build_trace(&dir, 64);
    let result = Command::new("sh")
        .args(["-c", "exec ./trace >&-"])
        .current_dir(dir.path())
        .env("UNAVAILABLE_CLOCK", "ticks")
        .env("GILT_TASK_RECORD", "events")
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(3));
    assert!(fs::read(dir.path().join("events")).unwrap().is_empty());
}

#[cfg(target_os = "linux")]
#[test]
fn replay_rejects_a_partially_written_trace() {
    let dir = compile_with_clock(
        "let now = clock.monotonic_ns();
         scope { spawn h(x = 1) { return x; } }
         let i = 0;
         while i < 100 { output.print(123456789); i = i + 1; }",
    );
    build_trace(&dir, 512);
    let recorded = Command::new("bash")
        .args(["-c", "trap '' XFSZ; ulimit -f 1 && exec ./trace"])
        .current_dir(dir.path())
        .env("UNAVAILABLE_CLOCK", "ticks")
        .env("GILT_TASK_RECORD", "events")
        .output()
        .unwrap();
    assert_eq!(recorded.status.code(), Some(3));
    assert_eq!(recorded.stderr, b"gilt: task trace write failed\n");
    let events = fs::read(dir.path().join("events")).unwrap();
    assert_eq!(events.len(), 1024);
    assert!(events.starts_with(b"tick 0\nstdout 0\n"));
    let replayed = traced(&dir, "GILT_TASK_REPLAY", "m").output().unwrap();
    assert_eq!(replayed.status.code(), Some(3));
    assert!(replayed.stdout.is_empty());
    assert!(matches!(
        replayed.stderr.as_slice(),
        b"gilt: incomplete task trace\n" | b"gilt: invalid task trace\n"
    ));
}

#[cfg(target_os = "linux")]
#[test]
fn replay_preserves_flush_failure_after_a_short_stdout_write() {
    let dir = compile_with_clock(
        "let now = clock.monotonic_ns();
         scope { spawn h(x = 123456789) { output.print(x); return x; } }",
    );
    build_trace(&dir, 64);
    let path = dir.path().join("output");
    fs::write(&path, [0; 1020]).unwrap();
    let recorded = Command::new("bash")
        .args(["-c", "trap '' XFSZ; ulimit -f 1 && exec ./trace >>output"])
        .current_dir(dir.path())
        .env("UNAVAILABLE_CLOCK", "ticks")
        .env("GILT_TASK_RECORD", "events")
        .output()
        .unwrap();
    assert_eq!(recorded.status.code(), Some(1));
    assert_eq!(&fs::read(path).unwrap()[1020..], b"1234");
    let events = fs::read_to_string(dir.path().join("events")).unwrap();
    assert!(events.ends_with("flush 1\ncomplete\n"));
    assert!(!events.contains("1234"));
    let replayed = traced(&dir, "GILT_TASK_REPLAY", "m").output().unwrap();
    assert_eq!(replayed.status.code(), Some(1));
    assert!(replayed.stdout.is_empty());
}

#[cfg(target_os = "linux")]
#[test]
fn replay_preserves_unavailable_stdout_and_failed_writes() {
    let dir = compile_with_clock(
        "let now = clock.monotonic_ns();
         scope { spawn h(x = 1) { return x; } }
         let i = 0;
         while i < 8192 { output.print(123456789); i = i + 1; }",
    );
    build_trace(&dir, 20000);
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    for (sink, message) in [
        (
            std::process::Stdio::from(fs::File::open("/dev/null").unwrap()),
            "std.v1.output requires writable stdout",
        ),
        (writer.into(), "write failed"),
    ] {
        let recorded = traced(&dir, "GILT_TASK_RECORD", "ticks")
            .stdout(sink)
            .output()
            .unwrap();
        let replayed = traced(&dir, "GILT_TASK_REPLAY", "m").output().unwrap();
        for result in [recorded, replayed] {
            assert_eq!(result.status.code(), Some(2), "{result:?}");
            assert_eq!(result.stderr, format!("gilt: {message}\n").as_bytes());
            assert!(result.stdout.is_empty());
        }
        fs::remove_file(dir.path().join("events")).unwrap();
    }
}

#[test]
fn replay_uses_wall_time_and_preserves_clock_overflow() {
    let dir = compile_with_clock(
        "let now = clock.wall_ns();
         assert(now == 20000000042);
         scope { spawn h(x = 1) { return x; } }
         output.print(now);",
    );
    build_trace(&dir, 64);
    for (clock, status, event) in [("", 0, "wall 20000000042"), ("overflow", 2, "wall-error 2")] {
        let recorded = traced(&dir, "GILT_TASK_RECORD", clock).output().unwrap();
        let replayed = traced(&dir, "GILT_TASK_REPLAY", "wall").output().unwrap();
        assert_eq!(recorded.status.code(), Some(status));
        assert_eq!(replayed.status, recorded.status);
        assert_eq!(replayed.stderr, recorded.stderr);
        assert!(replayed.stdout.is_empty());
        let path = dir.path().join("events");
        assert!(
            fs::read_to_string(&path)
                .unwrap()
                .lines()
                .any(|line| line == event)
        );
        fs::remove_file(path).unwrap();
    }
}

#[cfg(target_os = "linux")]
#[test]
fn replay_returns_recorded_flush_failure_on_writable_stdout() {
    let dir = compile_with_clock(
        "let now = clock.monotonic_ns();
         scope { spawn h(x = 1) { output.print(x); return x; } }",
    );
    build_trace(&dir, 64);
    let recorded = traced(&dir, "GILT_TASK_RECORD", "ticks")
        .stdout(fs::File::create("/dev/full").unwrap())
        .output()
        .unwrap();
    assert_eq!(recorded.status.code(), Some(1));
    let path = dir.path().join("events");
    let events = fs::read_to_string(&path).unwrap();
    assert!(events.ends_with("flush 1\ncomplete\n"));
    let replayed = traced(&dir, "GILT_TASK_REPLAY", "m").output().unwrap();
    assert_eq!(replayed.status.code(), Some(1));
    assert!(replayed.stdout.is_empty());
    fs::write(path, events.replace("number 0", "number 2")).unwrap();
    let invalid = traced(&dir, "GILT_TASK_REPLAY", "m").output().unwrap();
    assert_eq!(invalid.status.code(), Some(3));
    assert!(invalid.stdout.is_empty());
}

#[test]
fn replay_uses_recorded_ticks_and_omits_task_values() {
    let dir = compile_with_clock(
        "let end = clock.deadline_ns(100);
         scope(end) {
             spawn waiting(x = 987654) { yield; return x; }
             spawn done(x = 456789) { return x; }
             spawn skipped(x = 0) { assert(x); return x; }
             cancel(skipped);
             let answer = join(waiting);
             assert(answer == 987654);
         }
         output.print(42);",
    );
    build_trace(&dir, 64);
    let run = |mode: &str, clock: &str| traced(&dir, mode, clock).output().unwrap();
    let recorded = run("GILT_TASK_RECORD", "ticks");
    assert!(recorded.status.success(), "{recorded:?}");
    let events = fs::read_to_string(dir.path().join("events")).unwrap();
    assert_eq!(
        events,
        "tick 0\nstdout 0\ntick 1\ndeadline 101\ntick 2\nspawn 0\nspawn 1\nspawn 2\ntick 3\ncancelled 2\ntick 4\nrun 0\ntick 5\nyield 0\ntick 6\nrun 1\ntick 7\nsucceeded 1\ntick 8\nwake 0\ntick 9\nsucceeded 0\ntick 10\nnumber 0\nbyte 0\nflush 0\ncomplete\n"
    );
    let replayed = run("GILT_TASK_REPLAY", "m");
    assert!(replayed.status.success(), "{replayed:?}");
    assert_eq!(recorded.stdout, b"42\n");
    assert!(replayed.stdout.is_empty());
    let path = dir.path().join("events");
    fs::write(&path, events.strip_suffix("complete\n").unwrap()).unwrap();
    let missing = run("GILT_TASK_REPLAY", "m");
    assert_eq!(missing.status.code(), Some(3));
    assert_eq!(missing.stderr, b"gilt: incomplete task trace\n");
    fs::write(&path, events.replace("wake 0", "wake 1")).unwrap();
    let changed = run("GILT_TASK_REPLAY", "m");
    assert_eq!(changed.status.code(), Some(3));
    assert_eq!(
        changed.stderr,
        b"gilt: task trace diverged at event 20: expected wake 1, got wake 0\n"
    );
    assert!(changed.stdout.is_empty());
    fs::write(&path, events.replace("wake 0", "private line")).unwrap();
    let malformed = run("GILT_TASK_REPLAY", "m");
    assert_eq!(malformed.status.code(), Some(3));
    assert_eq!(
        malformed.stderr,
        b"gilt: task trace diverged at event 20: expected invalid event, got wake 0\n"
    );
    fs::write(&path, events.replace("complete\n", "spawn 3\ncomplete\n")).unwrap();
    let extra = run("GILT_TASK_REPLAY", "m");
    assert_eq!(extra.status.code(), Some(3));
    assert_eq!(
        extra.stderr,
        b"gilt: task trace diverged at event 27: expected spawn 3, got end\n"
    );
    fs::remove_file(&path).unwrap();
    build_trace(&dir, 26);
    assert!(run("GILT_TASK_RECORD", "ticks").status.success());
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        events.replace("complete", "incomplete")
    );
    let full = run("GILT_TASK_REPLAY", "m");
    assert_eq!(full.status.code(), Some(3));
    assert_eq!(full.stderr, b"gilt: incomplete task trace\n");
    fs::remove_file(dir.path().join("events")).unwrap();
    let unavailable = run("GILT_TASK_RECORD", "m");
    assert_eq!(unavailable.status.code(), Some(2));
    assert_eq!(
        fs::read_to_string(dir.path().join("events")).unwrap(),
        "tick-error 0\nfailure clock read failed\ncomplete\n"
    );
    let failed = run("GILT_TASK_REPLAY", "ticks");
    assert_eq!(failed.status.code(), Some(2));
    assert_eq!(failed.stderr, b"gilt: clock read failed\n");
}

#[test]
fn deadline_expires_a_child_with_multiple_moved_inputs_at_yield() {
    let result = run_with_clock(
        "record Pair { a: buffer, b: buffer }
         budget(2);
         buffer a[1,1] { buffer b[1,1] {
             let pair = Pair { a: move(a), b: move(b) };
             let end = clock.deadline_ns(3);
             scope(end) {
                 spawn h(Pair { a: x, b: y } = move(pair)) {
                     x[0] = y[0]; yield; assert(0); return x[0];
                 }
             }
             output.print(9);
         } else { assert(0); } } else { assert(0); }",
        "ticks",
    );
    assert_eq!(result.status.code(), Some(2));
    assert!(result.stdout.is_empty());
    assert_eq!(result.stderr, b"gilt: deadline expired\ntask 0: expired\n");
}

#[test]
fn nested_scopes_stop_suspended_children_at_the_earliest_deadline() {
    for (outer, inner) in [(9, 100), (100, 8)] {
        let result = run_with_clock(
            &format!(
                "let parent = clock.deadline_ns({outer});
                 let child = clock.deadline_ns({inner});
                 scope(parent) {{
                     scope(child) {{
                         spawn skipped(x = 0) {{ assert(x); return x; }}
                         cancel(skipped);
                         spawn waiting(x = 0) {{ yield; assert(x); return x; }}
                         spawn done(x = 1) {{ return x; }}
                         spawn pending(x = 0) {{ assert(x); return x; }}
                     }}
                 }}
                 output.print(9);"
            ),
            "ticks",
        );
        assert_eq!(result.status.code(), Some(2));
        assert!(result.stdout.is_empty());
        assert_eq!(result.stderr, b"gilt: deadline expired\ntask 0: cancelled\ntask 1: expired\ntask 2: succeeded\ntask 3: expired\n");
    }
}

#[test]
fn inner_timeout_cancels_outer_work_but_inherited_timeout_expires_both() {
    for (inner, outer_outcome) in [("scope(short)", "cancelled"), ("scope", "expired")] {
        let result = run_with_clock(
            &format!(
                "let end = clock.deadline_ns(10);
                 let short = clock.deadline_ns(4);
                 scope(end) {{
                     spawn outer(x = 0) {{ assert(x); return x; }}
                     {inner} {{
                         spawn inner(x = 0) {{ assert(x); return x; }}
                         let i = 0;
                         while i < 20 {{ i = i + 1; }}
                     }}
                 }}
                 output.print(9);"
            ),
            "ticks",
        );
        assert_eq!(result.status.code(), Some(2));
        assert_eq!(
            result.stderr,
            format!("gilt: deadline expired\ntask 0: {outer_outcome}\ntask 1: expired\n")
                .as_bytes()
        );
    }
}

#[test]
fn startup_checks_only_required_clocks_before_output() {
    for (operation, required, unused) in [
        ("wall_ns()", "wall", "monotonic"),
        ("monotonic_ns()", "monotonic", "wall"),
        ("deadline_ns(1)", "monotonic", "wall"),
    ] {
        let body = format!("output.print(1); let t = clock.{operation};");
        let failed = run_with_clock(&body, required);
        assert_eq!(failed.status.code(), Some(2));
        assert!(failed.stdout.is_empty(), "{operation}: {failed:?}");
        assert_eq!(failed.stderr, b"gilt: clock read failed\n");
        let passed = run_with_clock(&body, unused);
        assert!(passed.status.success(), "{operation}: {passed:?}");
        assert_eq!(passed.stdout, b"1\n");
    }
}

#[test]
fn logical_time_is_an_explicit_policy_input() {
    let result = scripted(
        "let wall = clock.wall_ns(); output.print(wall);
        let tick = clock.monotonic_ns(); output.print(tick);",
    );
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"20000000042\n1999999999\n");
    let logical: u64 = std::str::from_utf8(&result.stdout)
        .unwrap()
        .lines()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let mut policy = gilt::syntax::parse(&policy("now < 20000000043")).unwrap();
    engine::typecheck(&mut policy).unwrap();
    for (now, expected) in [(logical, true), (20000000043, false)] {
        let mut env = Env::from([("now".into(), Value::Number(now.into()))]);
        assert_eq!(
            engine::execute(&policy.functions[0], &mut env, &policy).unwrap(),
            Value::Bool(expected)
        );
    }
}

#[test]
fn logical_time_proof_replays_expiry_without_a_host_clock() {
    let dir = tempfile::tempdir().unwrap();
    for (body, exit) in [("now < 20000000043", 0), ("now <= 20000000043", 1)] {
        fs::write(dir.path().join("policy.gilt"), policy(body)).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir.path())
            .args(["--cli-version", "2", "prove", "policy.gilt", "--json"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(exit), "{output:?}");
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        let rows = report["results"].as_array().unwrap();
        let phase = |name: &str| rows.iter().find(|row| row["phase"] == name).unwrap();
        assert_eq!(phase("policy")["id"], "symbolic");
        let proof = phase("function");
        assert_eq!(proof["non_vacuity"], "sat");
        if exit == 0 {
            assert_eq!(proof["status"], "verified");
            assert_eq!(proof["counterexample_query"], "unsat");
        } else {
            assert_eq!(proof["status"], "failed");
            assert_eq!(proof["counterexample_replayed"], true);
            let error = &phase("diagnostic")["diagnostic"];
            assert_eq!(error["code"], "postcondition");
            assert_eq!(error["counterexample"]["now"], "20000000043");
        }
    }
}

#[test]
fn one_deadline_survives_wall_rollback_and_expires_at_equality() {
    let result = scripted(
        "let before = clock.wall_ns();
        let end = clock.deadline_ns(3);
        let first = clock.remaining_ns(end);
        let after = clock.wall_ns();
        let exact = clock.remaining_ns(end);
        let late = clock.remaining_ns(end);
        output.print(before); output.print(first); output.print(after);
        output.print(exact); output.print(late);",
    );
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"20000000042\n2\n10000000001\n0\n0\n");
}

#[test]
fn overflowing_deadline_stops_before_output() {
    let result = scripted(
        "let end = clock.deadline_ns(18446744071709551617);
        output.print(1);",
    );
    assert_eq!(result.status.code(), Some(2));
    assert_eq!(result.stderr, b"gilt: deadline overflow\n");
    assert!(result.stdout.is_empty());
}

#[test]
fn largest_representable_deadline_and_zero_duration_are_valid() {
    let result = scripted(
        "let end = clock.deadline_ns(18446744071709551616);
        let left = clock.remaining_ns(end);
        let immediate = clock.deadline_ns(0);
        let expired = clock.remaining_ns(immediate);
        output.print(left); output.print(expired);",
    );
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"18446744071709551615\n0\n");
}

#[test]
fn clock_access_is_explicit_and_deadlines_are_opaque() {
    let truncated = "program { import std.v1.clock; let t=clock.";
    assert_eq!(
        gilt::runtime::emit(truncated).unwrap_err().start,
        truncated.len()
    );
    for (body, expected) in [
        ("let t = clock.wall_ns();", "import std.v1.clock;"),
        (
            "import std.v1.clock; assert(clock.wall_ns());",
            "pure expression",
        ),
        (
            "import std.v1.clock; let t = clock.wall_ns(); let left = clock.remaining_ns(t);",
            "expected a deadline",
        ),
        (
            "import std.v1.clock; let end = clock.deadline_ns(1); end = 2;",
            "clock.remaining_ns",
        ),
        (
            "import std.v1.clock; if 1 { let end = clock.deadline_ns(1); } let left = clock.remaining_ns(end);",
            "expected a deadline",
        ),
    ] {
        let error = gilt::runtime::emit(&format!("program {{ {body} }}")).unwrap_err();
        assert!(error.message.contains(expected), "{error:?}");
    }
    let source = "program { import std.v1.clock; let t = clock.wall_ns(); assert(t); }";
    let error = gilt::runtime::verify(source).unwrap_err();
    assert_eq!(&source[error.start..error.end], "clock.wall_ns()");
    assert!(
        gilt::runtime::direct_runtime(source)
            .unwrap_err()
            .contains("std.v1.clock")
    );
    assert_eq!(
        gilt::runtime::verify(source).unwrap_err().code,
        "runtime-proof"
    );
    let policy = gilt::examples("fn now() -> u64 { clock.wall_ns() }");
    assert_eq!(policy.status, "failed");
    let unused = gilt::runtime::compile("program { import std.v1.clock; }", false, None).unwrap();
    assert!(unused.required_services.is_empty());
}
