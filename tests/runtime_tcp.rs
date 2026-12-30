#![cfg(target_os = "linux")]

use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    process::{Command, Stdio},
};
use wait_timeout::ChildExt;

const SOURCE: &str = "program {
    import std.v1.tcp;
    import std.v1.clock;
    import std.v1.output;
    import std.v1.stream;
    bytes data[8];
    let input=stream.read(data,1,7);
    let end=clock.deadline_ns(arg(3));
    let peer=tcp.connect(1,arg(2),end);
    let until=clock.deadline_ns(arg(4));
    let sent=tcp.write(peer,data,1,input.count,until);
    let done=tcp.close(peer);
    output.print(peer.ok); output.print(sent.ok); output.print(sent.count); output.print(done.ok);
}";

fn build(source: &str, prefix: &str, suffix: &str) -> tempfile::TempDir {
    let program = gilt::runtime::compile(source, false, None).unwrap();
    let mut services = vec!["clock", "stdin", "stdout"];
    if source.contains("store.memfd") {
        services.insert(1, "memfd");
    }
    if source.contains("store.create") || source.contains("store.memfd") {
        services.push("store");
    }
    services.push("tcp");
    assert_eq!(program.required_services, services);
    let dir = tempfile::tempdir().unwrap();
    let c = dir.path().join("app.c");
    let log = dir.path().join("log");
    fs::write(&c, format!("{prefix}{}{suffix}", program.code)).unwrap();
    gilt::native::compile_runtime(&c, &dir.path().join("app"), &log)
        .unwrap_or_else(|e| panic!("{e}: {}", fs::read_to_string(log).unwrap()));
    dir
}

const REPLAY: &str = "program {
    import std.v1.tcp;
    import std.v1.store;
    import std.v1.clock;
    import std.v1.output;
    import std.v1.stream;
    bytes data[8];
    let input=stream.read(data,1,7);
    let frame=store.create(5);
    let added=store.append(frame,data,1,input.count);
    assert(added.ok);
    let end=clock.deadline_ns(arg(3));
    let peer=tcp.connect(1,arg(2),end);
    let until=clock.deadline_ns(arg(4));
    let early=tcp.write(peer,frame,0,1,until);
    assert(early.invalid_data && early.count==0);
    let sealed=store.seal(frame);
    assert(sealed.ok);
    let long=tcp.write(peer,frame,3,2,until);
    let past=tcp.write(peer,frame,5,0,until);
    let huge=tcp.write(peer,frame,1,18446744073709551615,until);
    assert(long.invalid_data && past.invalid_data && huge.invalid_data);
    let empty=tcp.write(peer,frame,4,0,until);
    assert(empty.ok && empty.count==0);
    let first=tcp.write(peer,frame,0,sealed.count,until);
    let left=tcp.write(peer,frame,0,3,until);
    let right=tcp.write(peer,frame,1,3,until);
    let last=tcp.write(peer,frame,0,sealed.count,until);
    assert(first.ok && left.ok && right.ok && last.ok);
    output.print(first.count+left.count+right.count+last.count);
    let freed=store.release(frame);
    let late=tcp.write(peer,frame,0,0,until);
    assert(freed.ok && late.invalid_data);
    let done=tcp.close(peer);
    assert(done.ok);
}";

#[test]
fn memory_file_replays_the_same_ranges_with_and_without_sendfile() {
    let source = REPLAY.replace("store.create", "store.memfd").replace(
        "output.print(first.count",
        "output.print(first.sendfile_count+left.sendfile_count+right.sendfile_count+last.sendfile_count);
         output.print(first.count",
    );
    for (flags, expected) in [
        ("", "14\n14\n"),
        ("#define GILT_DISABLE_SENDFILE\n", "0\n14\n"),
    ] {
        let dir = build(
            &source,
            &format!("{flags}#define GILT_IO_PENDING_BYTES 10\n"),
            "",
        );
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port().into();
        assert_eq!(
            run(&dir, "127.0.0.1", port, 1_000_000_000, 1_000_000_000),
            expected
        );
        assert_eq!(receive_once(&listener), b"a\0\xffba\0\xff\0\xffba\0\xffb");
    }
}

#[test]
fn large_file_fallback_reuses_the_append_buffer() {
    let source = REPLAY.split_once("let frame=").unwrap().0.to_owned()
        + "
        let frame=store.memfd(196608); assert(frame.ok);
        let i=0;
        while i<49152 {
            let added=store.append(frame,data,1,input.count); assert(added.ok);
            i=i+1;
        }
        let sealed=store.seal(frame); assert(sealed.ok);
        let end=clock.deadline_ns(arg(3));
        let peer=tcp.connect(1,arg(2),end); assert(peer.ok);
        let pass=0;
        while pass<2 {
            let fresh=clock.deadline_ns(arg(4));
            let sent=tcp.write(peer,frame,3,196603,fresh);
            assert(sent.ok && sent.count==196603);
            output.print(sent.sendfile_count);
            pass=pass+1;
        }
    }";
    let inject = r#"
#define _GNU_SOURCE
#define GILT_IO_PENDING_BYTES 262144
#include <sys/sendfile.h>
#include <fcntl.h>
#include <unistd.h>
#include <errno.h>
#include <stdlib.h>
static ssize_t unavailable(int out,int in,off_t *pos,size_t size) {
    int required=F_SEAL_WRITE|F_SEAL_GROW|F_SEAL_SHRINK|F_SEAL_SEAL;
    int seals=fcntl(in,F_GET_SEALS);
    if(seals<0 || (seals&required)!=required) abort();
    errno=ENOSYS;
    return -1;
}
static ssize_t bounded_read(int fd,void *buf,size_t size,off_t offset) {
    if(size>65536) abort();
    return pread(fd,buf,size,offset);
}
static void *bounded_malloc(size_t size) {
    if(size>65536+1024) abort();
    return malloc(size);
}
#define malloc bounded_malloc
#define pread bounded_read
#define sendfile unavailable
"#;
    let frame = b"a\0\xffb".repeat(49152);
    for (flags, expected) in [(inject, "0\n0\n"), ("", "196603\n196603\n")] {
        let dir = build(&source, flags, "");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port().into();
        let receiver = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            listener
                .accept()
                .unwrap()
                .0
                .read_to_end(&mut bytes)
                .unwrap();
            bytes
        });
        assert_eq!(
            run(&dir, "127.0.0.1", port, 1_000_000_000, 1_000_000_000),
            expected
        );
        assert_eq!(receiver.join().unwrap(), frame[3..196606].repeat(2));
    }
}

#[test]
fn partial_sendfile_preserves_progress_deadline_and_transport_errors() {
    let source = format!(
        "{}
        let sent=tcp.write(peer,frame,1,3,until);
        output.print(sent.count); output.print(sent.sendfile_count);
        output.print(sent.timeout); output.print(sent.reset); output.print(sent.host_error);
        if sent.reset==0 {{
            let fresh=clock.deadline_ns(1000000000);
            let again=tcp.write(peer,frame,0,4,fresh);
            assert(again.ok && again.sendfile_count==4);
        }}
    }}",
        REPLAY
            .split_once("let first=")
            .unwrap()
            .0
            .replace("store.create", "store.memfd")
    );
    let inject = r#"
#define _GNU_SOURCE
#include <sys/socket.h>
#include <sys/sendfile.h>
#include <time.h>
#include <errno.h>
static int calls,buffered;
enum { FALLBACK, EXPIRE_FAST, EXPIRE_BUFFERED, SHUTDOWN, IO_ERROR, RESET, LATE_FAST, LATE_BUFFERED };
static int test_clock(clockid_t id,struct timespec *ts) {
    int status=clock_gettime(id,ts);
    if(id==CLOCK_MONOTONIC && ((MODE==EXPIRE_FAST && calls) || (MODE==EXPIRE_BUFFERED && buffered)
        || (MODE==LATE_FAST && calls>=2) || (MODE==LATE_BUFFERED && buffered>=2))) ts->tv_sec+=2;
    return status;
}
static ssize_t test_sendfile(int out,int in,off_t *pos,size_t size) {
    if(++calls==1) return sendfile(out,in,pos,1);
    if(calls==2 && MODE!=EXPIRE_FAST && MODE!=LATE_FAST) {
        if(MODE==SHUTDOWN) shutdown(out,SHUT_WR);
        else { errno=MODE==IO_ERROR?EIO:EOPNOTSUPP; return -1; }
    }
    return sendfile(out,in,pos,size);
}
static ssize_t test_send(int fd,const void *data,size_t size,int flags) {
    if(++buffered==1) return send(fd,data,1,flags);
    if(MODE==RESET) { errno=ECONNRESET; return -1; }
    return send(fd,data,size,flags);
}
#define clock_gettime test_clock
#define sendfile test_sendfile
#define send test_send
"#;
    for (mode, expected, bytes) in [
        ("FALLBACK", "3\n1\n0\n0\n0\n", &b"\0\xffba\0\xffb"[..]),
        ("EXPIRE_FAST", "1\n1\n1\n0\n0\n", b"\0a\0\xffb"),
        ("EXPIRE_BUFFERED", "2\n1\n1\n0\n0\n", b"\0\xffa\0\xffb"),
        ("SHUTDOWN", "1\n1\n0\n1\n0\n", b"\0"),
        ("IO_ERROR", "1\n1\n0\n0\n1\n", b"\0a\0\xffb"),
        ("RESET", "2\n1\n0\n1\n0\n", b"\0\xff"),
        ("LATE_FAST", "3\n3\n1\n0\n0\n", b"\0\xffba\0\xffb"),
        ("LATE_BUFFERED", "3\n1\n1\n0\n0\n", b"\0\xffba\0\xffb"),
    ] {
        let dir = build(&source, &format!("#define MODE {mode}\n{inject}"), "");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port().into();
        assert_eq!(
            run(&dir, "127.0.0.1", port, 1_000_000_000, 1_000_000_000),
            expected
        );
        assert_eq!(receive_once(&listener), bytes);
    }
}

#[test]
fn replays_sealed_ranges_with_only_one_frame_of_pending_bytes() {
    let dir = build(REPLAY, "#define GILT_IO_PENDING_BYTES 5\n", "");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().into();
    assert_eq!(
        run(&dir, "127.0.0.1", port, 1_000_000_000, 1_000_000_000),
        "14\n"
    );
    assert_eq!(receive_once(&listener), b"a\0\xffba\0\xff\0\xffba\0\xffb");
}

#[test]
fn short_store_writes_keep_the_deadline_and_leave_the_frame_intact() {
    let source = format!(
        "{}
        let sent=tcp.write(peer,frame,1,3,until);
        output.print(sent.count); output.print(sent.timeout); output.print(sent.reset);
        let fresh=clock.deadline_ns(1000000000);
        let again=tcp.write(peer,frame,0,4,fresh);
        assert(again.ok && again.count==4);
    }}",
        REPLAY.split_once("let first=").unwrap().0
    );
    let inject = r#"
#define _GNU_SOURCE
#define GILT_IO_PENDING_BYTES 5
#include <sys/socket.h>
#include <time.h>
#include <errno.h>
static int calls;
enum { SUCCESS, EXPIRE, BROKEN_PIPE, LATE };
static int test_clock(clockid_t id,struct timespec *ts) {
    int status=clock_gettime(id,ts);
    if(id==CLOCK_MONOTONIC && ((MODE==EXPIRE && calls) || (MODE==LATE && calls>=2))) ts->tv_sec+=2;
    return status;
}
static ssize_t test_send(int fd,const void *data,size_t size,int flags) {
    if(++calls==1) return send(fd,data,1,flags);
    if(calls==2 && MODE==BROKEN_PIPE) { errno=EPIPE; return -1; }
    return send(fd,data,size,flags);
}
#define clock_gettime test_clock
#define send test_send
"#;
    for (mode, expected, bytes) in [
        ("SUCCESS", "3\n0\n0\n", &b"\0\xffba\0\xffb"[..]),
        ("EXPIRE", "1\n1\n0\n", b"\0a\0\xffb"),
        ("BROKEN_PIPE", "1\n0\n1\n", b"\0a\0\xffb"),
        ("LATE", "3\n1\n0\n", b"\0\xffba\0\xffb"),
    ] {
        let dir = build(&source, &format!("#define MODE {mode}\n{inject}"), "");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port().into();
        assert_eq!(
            run(&dir, "127.0.0.1", port, 1_000_000_000, 1_000_000_000),
            expected
        );
        assert_eq!(receive_once(&listener), bytes);
    }
}

fn run(dir: &tempfile::TempDir, host: &str, port: u32, connect: u64, write: u64) -> String {
    let mut child = Command::new(dir.path().join("app"))
        .arg(host)
        .arg(port.to_string())
        .arg(connect.to_string())
        .arg(write.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"a\0\xffb").unwrap();
    if child
        .wait_timeout(std::time::Duration::from_secs(5))
        .unwrap()
        .is_none()
    {
        child.kill().unwrap();
        child.wait().unwrap();
        panic!("client exceeded deadline");
    }
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn review_requires_the_tcp_capability_and_rejects_unsupported_modes() {
    let dir = tempfile::tempdir().unwrap();
    let source = "program { import std.v1.clock; import std.v1.tcp; import std.v1.store;
        let end=clock.deadline_ns(10); let peer=tcp.connect(1,80,end);
        let frame=store.create(1); let added=store.decimal(frame,1); let sealed=store.seal(frame);
        let sent=tcp.write(peer,frame,0,sealed.count,end); let done=tcp.close(peer); }";
    fs::write(dir.path().join("client.gilt"), source).unwrap();
    let compile = |out: &str, args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir.path())
            .args(["runtime", "client.gilt", "--out", out])
            .args(args)
            .output()
            .unwrap()
    };
    let result = compile("original", &[]);
    assert!(result.status.success(), "{result:?}");
    let mut report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(
        report["imports"],
        serde_json::json!(["std.v1.clock", "std.v1.store", "std.v1.tcp"])
    );
    assert_eq!(
        report["required_services"],
        serde_json::json!(["clock", "store", "tcp"])
    );
    assert_eq!(report["io_limits"]["transfers"], 1);
    assert_eq!(report["evidence_kind"], "runtime-checks-only");
    report["required_services"] = serde_json::json!(["clock", "store"]);
    fs::write(
        dir.path().join("review.json"),
        serde_json::to_vec(&report).unwrap(),
    )
    .unwrap();
    for (flags, message) in [
        (&["--review", "review.json"][..], "required_services"),
        (&["--verify"], "runtime-proof"),
        (&["--backend", "direct"], "std.v1.tcp"),
    ] {
        let result = compile("rejected", flags);
        assert!(!result.status.success() && !dir.path().join("rejected").exists());
        assert!(
            String::from_utf8_lossy(&result.stdout).contains(message)
                || String::from_utf8_lossy(&result.stderr).contains(message),
            "{result:?}"
        );
    }
    for target in ["web", "wasm"] {
        let err = gilt::runtime::unsupported_output(source, target).unwrap();
        assert_eq!(&source[err.start..err.end], "tcp");
    }
    let unused = gilt::runtime::compile("program { import std.v1.tcp; }", false, None).unwrap();
    assert!(unused.required_services.is_empty());
    assert!(!unused.code.contains("sys/socket.h"));
}

fn receive_once(listener: &TcpListener) -> Vec<u8> {
    listener.set_nonblocking(true).unwrap();
    let mut bytes = Vec::new();
    listener
        .accept()
        .unwrap()
        .0
        .read_to_end(&mut bytes)
        .unwrap();
    assert!(listener.accept().is_err());
    bytes
}

#[test]
fn sends_exact_stdin_range_on_both_loopbacks() {
    let dir = build(SOURCE, "", "");
    for host in ["127.0.0.1", "::1"] {
        let listener = TcpListener::bind((host, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        assert_eq!(
            run(&dir, host, port.into(), 1_000_000_000, 1_000_000_000),
            "1\n1\n4\n1\n"
        );
        assert_eq!(receive_once(&listener), b"a\0\xffb");
    }
}

#[test]
fn tracing_rejects_byte_services_before_publication() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let gcc = dir.path().join("gcc");
    fs::write(
        &gcc,
        "#!/bin/sh\nexport PATH=\"$ORIGINAL_PATH\"\nexec gcc -DGILT_TASK_TRACE=8 \"$@\"\n",
    )
    .unwrap();
    fs::set_permissions(gcc, fs::Permissions::from_mode(0o700)).unwrap();
    let path = std::env::var("PATH").unwrap();
    for (source, service) in [
        (SOURCE, "tcp"),
        (
            "program { import std.v1.store; let b=store.create(4); }",
            "store",
        ),
    ] {
        fs::write(dir.path().join("main.gilt"), source).unwrap();
        let result = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir.path())
            .env("ORIGINAL_PATH", &path)
            .env("PATH", format!("{}:{path}", dir.path().display()))
            .args(["runtime", "main.gilt", "--out", "bad"])
            .output()
            .unwrap();
        assert!(!result.status.success(), "{service}");
        assert!(!dir.path().join("bad").exists());
        let c = gilt::runtime::emit(source).unwrap();
        fs::write(dir.path().join("app.c"), c).unwrap();
        let syntax = Command::new("gcc")
            .current_dir(dir.path())
            .args(["-DGILT_TASK_TRACE=8", "-fsyntax-only", "app.c"])
            .output()
            .unwrap();
        assert!(
            String::from_utf8_lossy(&syntax.stderr)
                .contains(&format!("task tracing does not support std.v1.{service}")),
            "{syntax:?}"
        );
    }
}

#[test]
fn rejects_invalid_endpoints_and_reports_refusal_and_expiry() {
    let source = format!(
        "{}output.print(peer.invalid_data); output.print(peer.timeout); output.print(peer.refused);
         output.print(sent.closed); output.print(done.closed); }}",
        SOURCE.split_once("output.print(peer.ok)").unwrap().0
    );
    let dir = build(&source, "", "");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().into();
    for (host, p) in [
        ("127.0.0.1", 0),
        ("127.0.0.1", 65536),
        ("127.1", port),
        ("127.0.0.1:80", port),
        ("[::1]", port),
        ("::1%lo", port),
        ("", port),
    ] {
        assert_eq!(run(&dir, host, p, 1_000_000_000, 1), "1\n0\n0\n1\n1\n");
    }
    assert_eq!(run(&dir, "127.0.0.1", port, 0, 1), "0\n1\n0\n1\n1\n");
    listener.set_nonblocking(true).unwrap();
    assert!(listener.accept().is_err());
    drop(listener);
    assert_eq!(
        run(&dir, "127.0.0.1", port, 1_000_000_000, 1),
        "0\n0\n1\n1\n1\n"
    );
}

#[test]
fn only_a_live_connection_can_send_or_close() {
    for (old, new, message) in [
        ("import std.v1.tcp;", "", "import std.v1.tcp"),
        ("tcp.write(peer", "tcp.write(input", "connection owned"),
        ("tcp.close(peer", "tcp.close(sent", "connection owned"),
        ("let sent=", "let dup=peer; let sent=", "expected `.`"),
        ("let sent=", "peer=0; let sent=", "read-only"),
        ("let sent=", "scope { let sent=", "task scopes"),
        ("input.count,until", "input.count,1", "expected a deadline"),
        ("bytes data", "let data", "fixed bytes array"),
    ] {
        let err = gilt::runtime::emit(&SOURCE.replace(old, new)).unwrap_err();
        assert!(err.message.contains(message), "{err:?}");
    }
    let source = SOURCE.replace(
        "let done=tcp.close(peer);",
        "let invalid=tcp.write(peer,data,8,1,until); assert(invalid.invalid_data);
         let huge=tcp.write(peer,data,18446744073709551615,2,until); assert(huge.invalid_data);
         let empty=tcp.write(peer,data,8,0,until); assert(empty.ok);
         let done=tcp.close(peer);
         let again=tcp.close(peer); assert(again.closed);
         let late=tcp.write(peer,data,0,1,until); assert(late.closed);",
    );
    let dir = build(&source, "", "");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().into();
    assert_eq!(
        run(&dir, "127.0.0.1", port, 1_000_000_000, 1_000_000_000),
        "1\n1\n4\n1\n"
    );
}

#[test]
fn late_connection_returns_its_handle_budget() {
    let source=SOURCE.replace("let until=", "assert(peer.timeout && peer.ok==0); let fresh=clock.deadline_ns(arg(3)); let again=tcp.connect(1,arg(2),fresh); assert(again.ok); let until=");
    let inject = r#"
#define _GNU_SOURCE
#define GILT_IO_HANDLES 1
#include <sys/socket.h>
#include <time.h>
#include <errno.h>
static int late;
static int test_clock(clockid_t id,struct timespec *ts) {
    int status=clock_gettime(id,ts);
    if(late && id==CLOCK_MONOTONIC) ts->tv_sec+=2;
    return status;
}
static int test_connect(int fd,const struct sockaddr *addr,socklen_t len) {
    if(IMMEDIATE) { late=1; return 0; }
    errno=EINPROGRESS;
    return -1;
}
static int test_status(int fd,int level,int opt,void *out,socklen_t *size) {
    *(int *)out=0;
    late=1;
    return 0;
}
#define connect test_connect
#define getsockopt test_status
#define clock_gettime test_clock
"#;
    for immediate in [0, 1] {
        let dir = build(
            &source,
            &format!("#define IMMEDIATE {immediate}\n{inject}"),
            "",
        );
        assert_eq!(
            run(&dir, "127.0.0.1", 1, 1_000_000_000, 1_000_000_000),
            "0\n0\n0\n0\n"
        );
    }
}

#[test]
fn interrupted_connect_finishes_on_the_same_socket() {
    let dir = build(
        SOURCE,
        r#"#define _GNU_SOURCE
#include <sys/socket.h>
#include <errno.h>
#include <stdlib.h>
static int interrupted(int fd,const struct sockaddr *addr,socklen_t len) {
    static int calls;
    if(calls++) abort();
    if(connect(fd,addr,len) && errno!=EINPROGRESS) abort();
    errno=EINTR;
    return -1;
}
#define connect interrupted
"#,
        "",
    );
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().into();
    assert_eq!(
        run(&dir, "127.0.0.1", port, 1_000_000_000, 1_000_000_000),
        "1\n1\n4\n1\n"
    );
    assert_eq!(receive_once(&listener), b"a\0\xffb");
}

#[test]
fn short_writes_keep_progress_across_interrupts_and_terminal_errors() {
    let prefix = r#"#define _GNU_SOURCE
#include <sys/socket.h>
#include <errno.h>
#include <stdlib.h>
static int mode;
static ssize_t test_send(int fd,const void *data,size_t size,int flags) {
    static int calls;
    if(!(flags&MSG_NOSIGNAL) || ++calls>5) abort();
    if(calls==1) return send(fd,data,2,flags);
    if(calls==2) { errno=EINTR; return -1; }
    if(calls==3) { errno=EAGAIN; return -1; }
    if(mode==1) return 0;
    if(mode==2) { errno=ECONNRESET; return -1; }
    if(mode==3) shutdown(fd,SHUT_WR);
    return send(fd,data,size,flags);
}
#define send test_send
#define main client
"#;
    let source = SOURCE.replace(
        "output.print(done.ok);",
        "output.print(sent.zero_progress); output.print(sent.reset);",
    );
    let dir = build(
        &source,
        prefix,
        "\n#undef main\nint main(int argc,char **argv){mode=atoi(argv[5]);return client(argc,argv);}\n",
    );
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    for (mode, expected) in [
        "1\n1\n4\n0\n0\n",
        "1\n0\n2\n1\n0\n",
        "1\n0\n2\n0\n1\n",
        "1\n0\n2\n0\n1\n",
    ]
    .iter()
    .enumerate()
    {
        let mut child = Command::new(dir.path().join("app"))
            .arg("127.0.0.1")
            .arg(port.to_string())
            .args(["1000000000", "1000000000"])
            .arg(mode.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(b"a\0\xffb").unwrap();
        let result = child.wait_with_output().unwrap();
        assert!(result.status.success(), "{result:?}");
        assert_eq!(result.stdout, expected.as_bytes());
        let bytes = receive_once(&listener);
        assert_eq!(bytes, if mode == 0 { &b"a\0\xffb"[..] } else { b"a\0" });
    }
}

#[test]
fn stalled_peer_times_out_with_the_exact_accepted_prefix() {
    let source = SOURCE
        .replace("bytes data[8]", "bytes data[65536]")
        .replace(
            "let sent=tcp.write(peer,data,1,input.count,until);",
            "let total=0; let more=1;
         while more {
             let sent=tcp.write(peer,data,0,65536,until);
             total=total+sent.count;
             more=sent.ok;
             assert(sent.ok || sent.timeout);
         }",
        )
        .replace(
            "output.print(sent.ok); output.print(sent.count);",
            "output.print(total);",
        );
    let dir = build(
        &source,
        r#"#define _GNU_SOURCE
#include <unistd.h>
#include <signal.h>
static void tick(int sig) {}
__attribute__((constructor)) static void start(void) {
    signal(SIGALRM,tick);
    ualarm(10000,10000);
}
"#,
        "",
    );
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().into();
    let start = std::time::Instant::now();
    let out = run(&dir, "127.0.0.1", port, 1_000_000_000, 300_000_000);
    let elapsed = start.elapsed();
    assert!((250..3000).contains(&elapsed.as_millis()), "{elapsed:?}");
    let fields = out.lines().collect::<Vec<_>>();
    assert_eq!(fields[0], "1");
    assert_eq!(fields[2], "1");
    let count = fields[1].parse::<usize>().unwrap();
    assert!(count > 0);
    let bytes = receive_once(&listener);
    assert_eq!(bytes.len(), count);
    let mut block = [0; 65536];
    block[1..5].copy_from_slice(b"a\0\xffb");
    for piece in bytes.chunks(block.len()) {
        assert_eq!(piece, &block[..piece.len()]);
    }
}

#[test]
fn failed_assertion_closes_the_socket_before_exit_observers_run() {
    let source = SOURCE.replace("let until=", "assert(peer.ok); assert(0); let until=");
    let dir = build(
        &source,
        r#"
#define _GNU_SOURCE
#define GILT_IO_HANDLES 1
#include <sys/socket.h>
static int observed;
static int observe_socket(int domain,int type,int protocol) {
    return observed=socket(domain,type,protocol);
}
#define socket observe_socket
#define main client
"#,
        r#"
#undef main
#include <fcntl.h>
static void check_exit(void) {
    if(observed<0 || fcntl(observed,F_GETFD)!=-1 || errno!=EBADF || io_available.handles!=1) abort();
    puts("closed");
}
int main(int argc,char **argv) {
    if(atexit(check_exit)) abort();
    return client(argc,argv);
}
"#,
    );
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let result = Command::new(dir.path().join("app"))
        .arg("127.0.0.1")
        .arg(listener.local_addr().unwrap().port().to_string())
        .arg("1000000000")
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(2), "{result:?}");
    assert_eq!(result.stdout, b"closed\n");
    assert!(receive_once(&listener).is_empty());
}

#[test]
fn handles_and_pending_bytes_return_after_early_exit() {
    let source = format!(
        "{}assert(peer.ok && sent.size_limit && sent.count==0);
         let second=tcp.connect(1,arg(2),end); assert(second.size_limit);
         let small=tcp.write(peer,data,1,2,until); assert(small.ok);
         output.print(small.count); return; }}",
        SOURCE.split_once("let done=").unwrap().0
    );
    let dir = build(
        &source,
        r#"#define GILT_IO_HANDLES 1
#define GILT_IO_ALLOCATIONS 0
#define GILT_IO_PENDING_BYTES 2
#define main client
"#,
        r#"
#undef main
#include <dirent.h>
static int descriptors(void) {
    DIR *dir=opendir("/proc/self/fd");
    if(!dir) abort();
    int n=0;
    while(readdir(dir)) n++;
    if(closedir(dir)) abort();
    return n;
}
int main(int argc,char **argv) {
    int initial=descriptors();
    if(client(argc,argv)) return 2;
    return descriptors()!=initial || io_available.handles!=1 || io_available.bytes!=2 ||
        io_available.allocations!=0 || io_transfers!=1;
}
"#,
    );
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().into();
    assert_eq!(
        run(&dir, "127.0.0.1", port, 1_000_000_000, 1_000_000_000),
        "2\n"
    );
    assert_eq!(receive_once(&listener), b"a\0");
}
