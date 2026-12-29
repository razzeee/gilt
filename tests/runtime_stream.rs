use std::{
    fs,
    io::Write,
    process::{Command, Stdio},
};

#[test]
fn stream_effects_require_explicit_native_bindings() {
    let source = "program { import std.v1.stream; let done=stream.flush(); assert(done.ok); }";
    assert!(
        gilt::runtime::verify(source)
            .unwrap_err()
            .message
            .contains("stream transfers")
    );
    for target in ["direct", "web", "wasm"] {
        assert!(
            gilt::runtime::unsupported_output(source, target)
                .unwrap()
                .message
                .contains("std.v1.stream")
        );
    }
    for (body, expected) in [
        ("let r=stream.flush();", "import std.v1.stream"),
        (
            "import std.v1.stream; assert(stream.flush());",
            "pure expression",
        ),
        (
            "import std.v1.stream; let r=stream.flush(); r=1;",
            "read-only",
        ),
        (
            "import std.v1.stream; scope { let r=stream.flush(); }",
            "task scopes",
        ),
        (
            "import std.v1.stream; let a[1]; let r=stream.read(a,0,1);",
            "bytes array",
        ),
    ] {
        let error = gilt::runtime::emit(&format!("program {{ {body} }}")).unwrap_err();
        assert!(error.message.contains(expected), "{body}: {error:?}");
    }
}

#[test]
fn eof_preserves_a_short_binary_record_and_legacy_output_order() {
    let c = gilt::runtime::emit(
        r#"program {
        import std.v1.stream;
        bytes data[4];
        let part = stream.read(data,0,4);
        assert(part.eof && part.count == 3);
        emit(65);
        let written = stream.write(data,0,part.count);
        assert(written.ok && written.count == 3);
        lines(1) { emit; }
    }"#,
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.c"), c).unwrap();
    fs::write(dir.path().join("lines"), b"last\n").unwrap();
    assert!(
        Command::new("gcc")
            .current_dir(dir.path())
            .arg("app.c")
            .status()
            .unwrap()
            .success()
    );
    let mut child = Command::new(dir.path().join("a.out"))
        .current_dir(dir.path())
        .arg("lines")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"\0\xffB").unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success());
    assert_eq!(result.stdout, b"A\0\xffBlast\n");
}

#[test]
fn task_tracing_rejects_streams_before_host_effects() {
    let c = gilt::runtime::emit(
        "program { import std.v1.stream; import std.v1.clock;
         bytes b[1]; let r=stream.write(b,0,1);
         let end=clock.deadline_ns(1000000000); scope(end) {} }",
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.c"), c).unwrap();
    assert!(
        Command::new("gcc")
            .current_dir(dir.path())
            .args(["-DGILT_TASK_TRACE=64", "app.c"])
            .status()
            .unwrap()
            .success()
    );
    for mode in ["GILT_TASK_RECORD", "GILT_TASK_REPLAY"] {
        let result = Command::new(dir.path().join("a.out"))
            .current_dir(dir.path())
            .env(mode, "events")
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(3));
        assert!(result.stdout.is_empty());
        assert_eq!(
            result.stderr,
            b"gilt: task tracing does not support std.v1.stream\n"
        );
        assert!(!dir.path().join("events").exists());
    }
}

#[cfg(target_os = "linux")]
fn run(body: &str, host: &str, services: &[&str]) {
    let source = format!("program {{ import std.v1.stream; bytes data[4]; {body} }}");
    let program = gilt::runtime::compile(&source, false, None).unwrap();
    assert_eq!(program.imports, ["std.v1.stream"]);
    assert_eq!(program.required_services, services);
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.c"), program.code).unwrap();
    fs::write(dir.path().join("host.c"), host).unwrap();
    assert!(
        Command::new("gcc")
            .current_dir(dir.path())
            .args([
                "app.c",
                "host.c",
                "-Wl,--wrap=read,--wrap=write,--wrap=fflush",
                "-o",
                "app"
            ])
            .status()
            .unwrap()
            .success()
    );
    let result = Command::new(dir.path().join("app")).output().unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stderr, b"");
}

#[test]
#[cfg(target_os = "linux")]
fn input_preserves_partial_progress_and_distinguishes_empty_eof_and_failure() {
    run(
        "let empty = stream.read(data,4,0);
         assert(empty.ok && empty.count == 0);
         let part = stream.read(data,1,3);
         assert(part.interrupted && part.count == 2);
         assert(data[0] == 0 && data[1] == 255 && data[2] == 42);
         let end = stream.read(data,3,1);
         assert(end.eof && end.count == 0);
         let failed = stream.read(data,0,1);
         assert(failed.host_error && failed.count == 0);",
        r#"#include <unistd.h>
#include <errno.h>
ssize_t __wrap_read(int fd, void *p, size_t n) {
    static int call;
    if(fd!=0 || !n) _exit(3);
    switch(call++) {
        case 0: *(unsigned char*)p=255; return 1;
        case 1: *(unsigned char*)p=42; return 1;
        case 2: errno=EINTR; return -1;
        case 3: return 0;
        default: errno=EIO; return -1;
    }
}
int __wrap_fflush(void *f) { return 0; }
ssize_t __wrap_write(int fd, const void *p, size_t n) { _exit(5); }
"#,
        &["stdin"],
    );
}

#[test]
#[cfg(target_os = "linux")]
fn output_stops_at_zero_progress_and_reports_flush_failure() {
    run(
        "data[1]=65; data[2]=255;
         let invalid = stream.write(data,3,2);
         assert(invalid.size_limit && invalid.count == 0);
         let stalled = stream.write(data,1,2);
         assert(stalled.zero_progress && stalled.count == 1);
         let interrupted = stream.write(data,1,2);
         assert(interrupted.interrupted && interrupted.count == 1);
         let sent = stream.write_error(data,2,1);
         assert(sent.ok && sent.count == 1);
         let flushed = stream.flush_error();
         assert(flushed.host_error && flushed.count == 0);
         let done = stream.flush();
         assert(done.ok);",
        r#"#include <unistd.h>
#include <stdio.h>
#include <errno.h>
ssize_t __wrap_read(int fd, void *p, size_t n) { _exit(5); }
ssize_t __wrap_write(int fd, const unsigned char *p, size_t n) {
    static int call;
    switch(call++) {
        case 0: if(fd==1 && n==2 && *p==65) return 1; break;
        case 1: if(fd==1 && n==1 && *p==255) return 0; break;
        case 2: if(fd==1 && n==2 && *p==65) return 1; break;
        case 3: errno=EINTR; return -1;
        case 4: if(fd==2 && n==1 && *p==255) return 1; break;
    }
    _exit(4);
}
int __wrap_fflush(FILE *f) {
    static int errors;
    if(f==stderr && errors++) { errno=EIO; return EOF; }
    return 0;
}
"#,
        &["stderr", "stdout"],
    );
}
