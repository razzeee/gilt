use std::{
    fs,
    io::{Read, Write},
    process::{Command, Stdio},
};

fn utf8_reader(body: &str) -> tempfile::TempDir {
    let source = format!("program {{ import std.v1.stream; let points[64]; {body} }}");
    let program = gilt::runtime::compile(&source, false, None).unwrap();
    assert_eq!(program.required_services, ["stdin", "stdout"]);
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.c"), program.code).unwrap();
    assert!(
        Command::new("gcc")
            .current_dir(dir.path())
            .arg("app.c")
            .status()
            .unwrap()
            .success()
    );
    dir
}

fn check_splits(dir: &tempfile::TempDir, bytes: &[u8], expected: &str) {
    let path = dir.path().join("input");
    fs::write(&path, bytes).unwrap();
    for split in 0..=bytes.len() {
        let output = Command::new(dir.path().join("a.out"))
            .arg(split.to_string())
            .stdin(fs::File::open(&path).unwrap())
            .output()
            .unwrap();
        assert!(output.status.success(), "split {split}: {output:?}");
        assert!(output.stderr.is_empty());
        assert_eq!(output.stdout, expected.as_bytes(), "split {split}");
    }
}

#[test]
fn utf8_reads_preserve_scalars_at_every_byte_boundary() {
    let dir = utf8_reader(
        "let limit=arg(1);
         let total=0;
         while 1 {
             let part=stream.read_utf8(points,limit);
             if total==0 && limit==arg(1) { assert(part.count==limit); }
             total=total+part.count;
             assert(part.stdin && part.read && part.offset==total);
             if part.eof { assert(part.count==0 && part.scalars==0); return; }
             assert(part.ok && part.count<=limit && part.scalars<=part.count);
             let i=0;
             while i<part.scalars { print(points[i]); i=i+1; }
             limit=64;
         }",
    );
    for text in [
        "",
        "A\0é水🦀e\u{301}",
        "\u{7f}\u{80}\u{7ff}\u{800}\u{d7ff}\u{e000}\u{ffff}\u{10000}\u{10ffff}",
    ] {
        let expected: String = text.chars().map(|c| format!("{}\n", c as u32)).collect();
        check_splits(&dir, text.as_bytes(), &expected);
    }
}

#[test]
fn malformed_utf8_reports_the_original_lead_byte_without_echoing_input() {
    let dir = utf8_reader(
        "let limit=arg(1);
         while 1 {
             let part=stream.read_utf8(points,limit);
             if part.invalid_data {
                 assert(part.ok==0 && part.eof==0 && part.stdin && part.read);
                 print(part.offset);
                 print(part.truncated);
                 let again=stream.read_utf8(points,64);
                 assert(again.invalid_data && again.offset==part.offset && again.count==0);
                 return;
             }
             assert(part.ok);
             limit=64;
         }",
    );
    for suffix in [
        &b"\x80"[..],
        b"\xc0\x80",
        b"\xc1\xbf",
        b"\xc2A",
        b"\xe1\x80A",
        b"\xf1\x80\x80A",
        b"\xe0\x9f\xbf",
        b"\xed\xa0",
        b"\xed\xbf\xbf",
        b"\xf0\x8f\xbf\xbf",
        b"\xf4\x90",
        b"\xf5",
        b"\xff",
        b"\xc2",
        b"\xe0\xa0",
        b"\xf0\x90\x80",
    ] {
        let bytes = ["éprivate".as_bytes(), suffix].concat();
        let error = std::str::from_utf8(&bytes).unwrap_err();
        let offset = error.valid_up_to();
        let truncated = u8::from(error.error_len().is_none());
        check_splits(&dir, &bytes, &format!("{offset}\n{truncated}\n"));
    }
}

#[test]
fn stream_effects_require_explicit_native_bindings() {
    let source = "program { import std.v1.stream; let done=stream.flush(); assert(done.ok); }";
    let error = gilt::runtime::verify(source).unwrap_err();
    assert_eq!(&source[error.start..error.end], "stream.flush()");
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
            "import std.v1.clock; import std.v1.stream;
             let end=clock.deadline_ns(10); scope(end) { let r=stream.close(); }",
            "task scopes",
        ),
        (
            "import std.v1.stream; let a[1]; let r=stream.read(a,0,1);",
            "bytes array",
        ),
        (
            "import std.v1.stream; bytes a[1]; let r=stream.read_utf8(a,1);",
            "scalar array",
        ),
        (
            "import std.v1.stream; bytes a[1]; let r=stream.read(a,0,1); assert(r.scalars);",
            "outcome field",
        ),
        (
            "import std.v1.stream; bytes a[1]; let b[1];
             let r=stream.read_utf8(b,1); let s=stream.read(a,0,1);",
            "cannot mix",
        ),
    ] {
        let error = gilt::runtime::emit(&format!("program {{ {body} }}")).unwrap_err();
        assert!(error.message.contains(expected), "{body}: {error:?}");
    }
}

#[test]
fn rejected_list_header_leaves_unread_bytes_for_stream_input() {
    let c = gilt::runtime::emit(
        "program {
            import std.v1.stream;
            record Item { n: u8 }
            bytes data[3];
            budget(1);
            list<Item> a[1] {
                read_lists(a) { assert(0); } else {
                    let tail=stream.read(data,0,3);
                    assert(tail.eof && tail.count==2);
                    emit(data[0]); emit(data[1]);
                }
            }
        }",
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.c"), c).unwrap();
    assert!(
        Command::new("gcc")
            .current_dir(dir.path())
            .arg("app.c")
            .status()
            .unwrap()
            .success()
    );
    let (reader, mut writer) = std::io::pipe().unwrap();
    writer.write_all(b"GL!\0\xff").unwrap();
    drop(writer);
    let result = Command::new(dir.path().join("a.out"))
        .stdin(reader)
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"\0\xff");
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
fn broken_pipe_is_recoverable_and_unavailable_streams_fail_before_execution() {
    let c = gilt::runtime::emit(
        "program { import std.v1.stream; bytes b[1];
         let input=stream.read(b,0,0);
         let sent=stream.write(b,0,1);
         assert(sent.write && sent.stdout && sent.host_error && sent.count==0);
         bytes flags[4]; flags[0]=sent.write; flags[1]=sent.stdout;
         flags[2]=sent.host_error; flags[3]=sent.count;
         let report=stream.write_error(flags,0,4);
         let err=stream.flush_error(); assert(err.ok); }",
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    let source = dir.path().join("app.c");
    fs::write(&source, c).unwrap();
    assert!(
        Command::new("gcc")
            .arg(&source)
            .arg("-o")
            .arg(&app)
            .status()
            .unwrap()
            .success()
    );
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let broken = Command::new(&app).stdout(writer).output().unwrap();
    assert!(broken.status.success(), "{broken:?}");
    assert_eq!(broken.stderr, [1, 1, 1, 0]);
    for service in ["stdin", "stdout", "stderr"] {
        let mut command = Command::new(&app);
        match service {
            "stdin" => command.stdin(fs::File::create(dir.path().join("write-only")).unwrap()),
            "stdout" => command.stdout(fs::File::open(&source).unwrap()),
            _ => command.stderr(fs::File::open(&source).unwrap()),
        };
        let result = command.output().unwrap();
        assert_eq!(result.status.code(), Some(2), "{service}");
        assert!(result.stdout.is_empty());
        let expected = match service {
            "stdin" => "gilt: std.v1.stream requires readable stdin\n",
            "stdout" => "gilt: std.v1.stream requires writable stdout\n",
            _ => "",
        };
        assert_eq!(result.stderr, expected.as_bytes());
    }
}

#[test]
fn failed_workers_release_the_stream_once_after_join() {
    let c = gilt::runtime::emit(
        "program { import std.v1.stream;
         bytes b[1]; let r=stream.write(b,0,0);
         scope {
             spawn first(x=0) { assert(x); return x; }
             spawn second(x=0) { assert(x); return x; }
         } }",
    )
    .unwrap();
    let probe = r#"#define _GNU_SOURCE
#include <pthread.h>
#include <unistd.h>
static _Thread_local int joined;
static int tracked_join(pthread_t thread,void **result) {
    int status=pthread_join(thread,result);
    joined=!status;
    return status;
}
static int tracked_close(int fd) {
    if(!joined) _exit(70);
    if(close(fd)) _exit(71);
    write(1,"closed",6);
    return 0;
}
#define pthread_join tracked_join
#define close tracked_close
"#;
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.c"), format!("{probe}{c}")).unwrap();
    assert!(
        Command::new("gcc")
            .current_dir(dir.path())
            .args(["-pthread", "-DGILT_TASK_WORKERS=2", "app.c"])
            .status()
            .unwrap()
            .success()
    );
    let result = Command::new(dir.path().join("a.out")).output().unwrap();
    assert_eq!(result.status.code(), Some(2), "{result:?}");
    assert_eq!(result.stdout, b"closed");
    assert!(result.stderr.starts_with(b"gilt: assertion failed"));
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
    let (mut reader, mut writer) = std::io::pipe().unwrap();
    writer.write_all(b"complete\n").unwrap();
    drop(writer);
    let replay = Command::new(dir.path().join("a.out"))
        .env("GILT_TASK_REPLAY", "/dev/stdin")
        .stdin(reader.try_clone().unwrap())
        .output()
        .unwrap();
    assert_eq!(replay.status.code(), Some(3));
    assert!(replay.stdout.is_empty());
    assert_eq!(
        replay.stderr,
        b"gilt: task tracing does not support std.v1.stream\n"
    );
    let mut remaining = Vec::new();
    reader.read_to_end(&mut remaining).unwrap();
    assert_eq!(remaining, b"complete\n");
}

#[cfg(target_os = "linux")]
fn run(body: &str, host: &str, services: &[&str]) -> Vec<u8> {
    let source = format!("program {{ import std.v1.stream; bytes data[4]; {body} }}");
    let program = gilt::runtime::compile(&source, false, None).unwrap();
    assert_eq!(program.imports, ["std.v1.stream"]);
    assert_eq!(program.required_services, services);
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.c"), program.code).unwrap();
    let check = r#"#include <sys/stat.h>
static int same_stream(int fd, int expected) {
    struct stat a,b;
    return fd>=3 && !fstat(fd,&a) && !fstat(expected,&b) &&
        a.st_dev==b.st_dev && a.st_ino==b.st_ino;
}
"#;
    fs::write(dir.path().join("host.c"), format!("{check}{host}")).unwrap();
    let mut gcc = Command::new("gcc");
    if host.contains("__wrap_close") {
        gcc.arg("-Wl,--wrap=close");
    }
    assert!(
        gcc.current_dir(dir.path())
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
    result.stdout
}

#[test]
#[cfg(target_os = "linux")]
fn interrupted_utf8_read_preserves_the_pending_scalar() {
    let output = run(
        "let points[4];
         let first=stream.read_utf8(points,4);
         assert(first.ok && first.count==2 && first.scalars==0);
         let empty=stream.read_utf8(points,0);
         assert(empty.ok && empty.offset==2 && empty.count==0);
         let large=stream.read_utf8(points,5);
         assert(large.size_limit && large.offset==2 && large.count==0);
         let paused=stream.read_utf8(points,4);
         assert(paused.interrupted && paused.offset==2 && paused.count==0);
         let last=stream.read_utf8(points,4);
         assert(last.ok && last.count==2 && last.offset==4);
         assert(last.scalars==1 && points[0]==129408);
         let end=stream.read_utf8(points,4);
         assert(end.eof && end.offset==4 && end.invalid_data==0);
         emit(first.ok); emit(first.count); emit(first.scalars);
         emit(empty.ok); emit(empty.offset); emit(empty.count);
         emit(large.size_limit); emit(large.offset); emit(large.count);
         emit(paused.interrupted); emit(paused.offset); emit(paused.count);
         emit(last.ok); emit(last.count); emit(last.offset); emit(last.scalars);
         emit(end.eof); emit(end.offset); emit(end.invalid_data); print(points[0]);",
        r#"#include <unistd.h>
#include <errno.h>
ssize_t __wrap_read(int fd, void *p, size_t n) {
    static int call;
    unsigned char *b=p;
    if(!same_stream(fd,0) || n!=4) _exit(3);
    switch(call++) {
        case 0: b[0]=0xf0; b[1]=0x9f; return 2;
        case 1: errno=EINTR; return -1;
        case 2: b[0]=0xa6; b[1]=0x80; return 2;
        default: return 0;
    }
}
int __wrap_fflush(void *f) { return 0; }
ssize_t __wrap_write(int fd, const void *p, size_t n) { _exit(5); }
"#,
        &["stdin", "stdout"],
    );
    assert_eq!(
        output,
        [
            &[1, 2, 0, 1, 2, 0, 1, 2, 0, 1, 2, 0, 1, 2, 4, 1, 1, 4, 0][..],
            b"129408\n"
        ]
        .concat()
    );
}

#[test]
#[cfg(target_os = "linux")]
fn input_preserves_partial_progress_and_distinguishes_empty_eof_and_failure() {
    let output = run(
        "let empty = stream.read(data,4,0);
         assert(empty.ok && empty.count == 0);
         let part = stream.read(data,1,3);
         assert(part.interrupted && part.count == 2);
         assert(data[0] == 0 && data[1] == 255 && data[2] == 42);
         let end = stream.read(data,3,1);
         assert(end.eof && end.count == 0);
         let failed = stream.read(data,0,1);
         assert(failed.host_error && failed.count == 0);
         emit(empty.ok); emit(empty.count); emit(part.interrupted); emit(part.count);
         emit(data[0]); emit(data[1]); emit(data[2]); emit(end.eof); emit(end.count);
         emit(failed.host_error); emit(failed.count);",
        r#"#include <unistd.h>
#include <errno.h>
ssize_t __wrap_read(int fd, void *p, size_t n) {
    static int call;
    if(!same_stream(fd,0) || !n) _exit(3);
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
        &["stdin", "stdout"],
    );
    assert_eq!(output, [1, 0, 1, 2, 0, 255, 42, 1, 0, 1, 0]);
}

#[test]
#[cfg(target_os = "linux")]
fn close_consumes_each_stream_once_even_on_failure_and_preserves_legacy_output() {
    let output = run(
        "let input=stream.close_input();
         assert(input.ok && input.close && input.stdin);
         let readback=stream.read(data,0,1);
         assert(readback.closed && readback.count==0);
         let out=stream.close();
         assert(out.close && out.stdout && out.host_error && out.count==0);
         let again=stream.close();
         assert(again.closed && again.close);
         let sent=stream.write(data,0,1);
         assert(sent.closed && sent.write);
         let flushed=stream.flush();
         assert(flushed.closed && flushed.flush);
         let err=stream.close_error();
         assert(err.close && err.stderr && err.ok);
         emit(65); emit(input.ok); emit(input.close); emit(input.stdin);
         emit(readback.closed); emit(readback.count); emit(out.close); emit(out.stdout);
         emit(out.host_error); emit(out.count); emit(again.closed); emit(again.close);
         emit(sent.closed); emit(sent.write); emit(flushed.closed); emit(flushed.flush);
         emit(err.close); emit(err.stderr); emit(err.ok);",
        r#"#include <unistd.h>
#include <stdio.h>
#include <errno.h>
int __real_close(int);
int __wrap_close(int fd) {
    static int call;
    if(!same_stream(fd,call) || ++call>3 || __real_close(fd)) _exit(4);
    if(call==2) { errno=EIO; return -1; }
    return 0;
}
ssize_t __wrap_read(int fd, void *p, size_t n) { _exit(5); }
ssize_t __wrap_write(int fd, const void *p, size_t n) { _exit(5); }
int __real_fflush(FILE *);
int __wrap_fflush(FILE *f) { return __real_fflush(f); }
"#,
        &["stderr", "stdin", "stdout"],
    );
    assert_eq!(
        output,
        [65, 1, 1, 1, 1, 0, 1, 1, 1, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1]
    );
}

#[test]
#[cfg(target_os = "linux")]
fn close_reports_the_flush_failure_even_when_releasing_the_descriptor_fails() {
    let output = run(
        "let first=stream.close_error();
         assert(first.flush && first.close==0 && first.stderr && first.count==0);
         assert(first.permission_denied && first.host_error==0 && first.ok==0);
         let second=stream.close_error();
         assert(second.close && second.closed);
         emit(first.flush); emit(first.close); emit(first.stderr); emit(first.count);
         emit(first.permission_denied); emit(first.host_error); emit(first.ok);
         emit(second.close); emit(second.closed);",
        r#"#include <unistd.h>
#include <stdio.h>
#include <errno.h>
int __real_close(int);
int __real_fflush(FILE *);
int __wrap_fflush(FILE *f) {
    if(f!=stderr) return __real_fflush(f);
    errno=EACCES;
    return EOF;
}
int __wrap_close(int fd) {
    if(!same_stream(fd,2) || __real_close(fd)) _exit(4);
    putchar('C');
    errno=EIO;
    return -1;
}
ssize_t __wrap_read(int fd, void *p, size_t n) { _exit(5); }
ssize_t __wrap_write(int fd, const void *p, size_t n) { _exit(5); }
"#,
        &["stderr", "stdout"],
    );
    assert_eq!(output, [67, 1, 0, 1, 0, 1, 0, 0, 1, 1]);
}

#[test]
#[cfg(target_os = "linux")]
fn failures_identify_the_operation_stream_and_first_untransferred_byte() {
    let output = run(
        "let part=stream.read(data,1,3);
         assert(part.read && part.stdin && part.host_error && part.count==1 && part.offset==2);
         let denied=stream.read(data,0,1);
         assert(denied.permission_denied && denied.host_error==0 && denied.count==0);
         let blocked=stream.write(data,1,3);
         assert(blocked.flush && blocked.stdout && blocked.permission_denied && blocked.count==0);
         let late=stream.write_error(data,1,3);
         assert(late.write && late.stderr && late.timeout && late.host_error==0 && late.count==1 && late.offset==2);
         let failed=stream.write(data,0,4);
         assert(failed.host_error && failed.write && failed.stdout && failed.count==2);
         emit(part.read); emit(part.stdin); emit(part.host_error); emit(part.count); emit(part.offset);
         emit(denied.permission_denied); emit(denied.host_error); emit(denied.count);
         emit(blocked.flush); emit(blocked.stdout); emit(blocked.permission_denied); emit(blocked.count);
         emit(late.write); emit(late.stderr); emit(late.timeout); emit(late.host_error); emit(late.count); emit(late.offset);
         emit(failed.host_error); emit(failed.write); emit(failed.stdout); emit(failed.count);",
        r#"#include <unistd.h>
#include <stdio.h>
#include <errno.h>
ssize_t __wrap_read(int fd, void *p, size_t n) {
    static int call;
    if(!call++) return 1;
    errno=call==2?EIO:EACCES;
    return -1;
}
int __wrap_fflush(FILE *f) {
    static int call;
    if(call++) return 0;
    errno=EPERM;
    return EOF;
}
ssize_t __wrap_write(int fd, const void *p, size_t n) {
    static int call;
    switch(call++) {
        case 0: if(n!=3) _exit(4); return 1;
        case 1: errno=ETIMEDOUT; return -1;
        case 2: return 2;
        default: errno=EIO; return -1;
    }
}
"#,
        &["stderr", "stdin", "stdout"],
    );
    assert_eq!(
        output,
        [
            1, 1, 1, 1, 2, 1, 0, 0, 1, 1, 1, 0, 1, 1, 1, 0, 1, 2, 1, 1, 1, 2
        ]
    );
}

#[test]
#[cfg(target_os = "linux")]
fn output_stops_at_zero_progress_and_reports_flush_failure() {
    let output = run(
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
         assert(done.ok);
         emit(invalid.size_limit); emit(invalid.count); emit(stalled.zero_progress); emit(stalled.count);
         emit(interrupted.interrupted); emit(interrupted.count); emit(sent.ok); emit(sent.count);
         emit(flushed.host_error); emit(flushed.count); emit(done.ok);",
        r#"#include <unistd.h>
#include <stdio.h>
#include <errno.h>
ssize_t __wrap_read(int fd, void *p, size_t n) { _exit(5); }
ssize_t __wrap_write(int fd, const unsigned char *p, size_t n) {
    static int call;
    switch(call++) {
        case 0: if(same_stream(fd,1) && n==2 && *p==65) return 1; break;
        case 1: if(same_stream(fd,1) && n==1 && *p==255) return 0; break;
        case 2: if(same_stream(fd,1) && n==2 && *p==65) return 1; break;
        case 3: errno=EINTR; return -1;
        case 4: if(same_stream(fd,2) && n==1 && *p==255) return 1; break;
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
    assert_eq!(output, [1, 0, 1, 1, 1, 1, 1, 1, 1, 0, 1]);
}
