use std::{
    fs,
    io::{BufRead, BufReader, ErrorKind, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const SOURCE: &str = "program {
    import std.v1.clock;
    import std.v1.http;
    import std.v1.output;
    bytes data[4];
    let end=clock.deadline_ns(arg(5));
    let r=http.get(1,data,arg(2),arg(3),arg(4),end);
    output.print(r.ok); output.print(r.status); output.print(r.count);
    output.print(r.status_error); output.print(r.transport_error); output.print(r.invalid_data);
    output.print(r.timeout); output.print(r.size_limit);
    output.print(data[0]); output.print(data[1]); output.print(data[2]); output.print(data[3]);
    output.print(r.host_error);
}";

fn build() -> tempfile::TempDir {
    build_with("", "")
}

fn build_with(prefix: &str, suffix: &str) -> tempfile::TempDir {
    let program = gilt::runtime::compile(SOURCE, false, None).unwrap();
    assert_eq!(program.required_services, ["clock", "http", "stdout"]);
    let dir = tempfile::tempdir().unwrap();
    let c = dir.path().join("app.c");
    let log = dir.path().join("log");
    fs::write(&c, format!("{prefix}{}{suffix}", program.code)).unwrap();
    gilt::native::compile_runtime(&c, &dir.path().join("app"), &log)
        .unwrap_or_else(|e| panic!("{e}: {}", fs::read_to_string(log).unwrap()));
    dir
}

#[test]
fn get_checks_https_identity_and_destination_before_sending_data() {
    let dir = build_with(
        r#"#define GILT_STREAM_HTTP
#define _GNU_SOURCE
#include <curl/curl.h>
static CURLcode test_perform(CURL *curl) {
    if(curl_easy_setopt(curl,CURLOPT_CAINFO,"trusted.pem") ||
       curl_easy_setopt(curl,CURLOPT_CAPATH,"empty")) return CURLE_FAILED_INIT;
    return curl_easy_perform(curl);
}
#define curl_easy_perform test_perform
#define main run_get
"#,
        r#"
#undef main
#include <dirent.h>
static int descriptors(void) {
    DIR *dir=opendir("/proc/self/fd");
    if(!dir) exit(2);
    int count=0;
    errno=0;
    while(readdir(dir)) count++;
    if(errno || closedir(dir)) exit(2);
    return count;
}
int main(int argc,char **argv) {
    if(argc!=7) return run_get(argc,argv);
    int initial=descriptors();
    for(int i=0;i<2;i++) {
        if(run_get(argc,argv)) return 2;
        if(i==1 && !strcmp(argv[6],"hold-budget") && !reserve_io((IoCost){1,1,260}))
            return 2;
        if(i==1 && !strcmp(argv[6],"hold-fd") && dup(STDOUT_FILENO)<0)
            return 2;
        if(io_available.handles!=GILT_IO_HANDLES ||
           io_available.allocations!=GILT_IO_ALLOCATIONS ||
           io_available.bytes!=GILT_IO_PENDING_BYTES || io_transfers!=GILT_IO_TRANSFERS) {
            fputs("I/O budget changed\n",stderr);
            return 1;
        }
        if(descriptors()!=initial) {
            fputs("descriptor count changed\n",stderr);
            return 1;
        }
    }
    return 0;
}
"#,
    );
    let result = Command::new("python3")
        .arg("-I")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/https_fixture.py"))
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
}

#[test]
fn get_reports_local_transfer_failures_as_host_errors() {
    for code in ["CURLE_OUT_OF_MEMORY", "CURLE_FAILED_INIT"] {
        let dir = build_with(
            "",
            &format!("\nCURLcode curl_easy_perform(CURL *handle) {{ return {code}; }}\n"),
        );
        let result = Command::new(dir.path().join("app"))
            .args(["http://127.0.0.1:1/", "4", "128", "500", "2000000000"])
            .output()
            .unwrap();
        assert!(result.status.success(), "{code}: {result:?}");
        assert_eq!(
            result.stdout, b"0\n0\n0\n0\n0\n0\n0\n0\n0\n0\n0\n0\n1\n",
            "{code}"
        );
    }
}

fn fetch(app: &Path, response: &[u8], headers: u64, stall: bool) -> Vec<u64> {
    let deadline = if stall { 300_000_000 } else { 2_000_000_000 };
    fetch_with(app, headers, deadline, |mut socket| {
        socket.write_all(response).unwrap();
        if stall {
            assert_eq!(socket.read(&mut [0]).unwrap(), 0);
        }
    })
}

fn fetch_with(app: &Path, headers: u64, deadline_ns: u64, respond: impl Fn(TcpStream)) -> Vec<u64> {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut child = Command::new(app)
        .arg(format!("http://{}/reading", listener.local_addr().unwrap()))
        .arg("4")
        .arg(headers.to_string())
        .arg("500")
        .arg(deadline_ns.to_string())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let start = Instant::now();
    let mut requests = 0;
    loop {
        if start.elapsed() > Duration::from_secs(5) {
            let _ = child.kill();
            child.wait().unwrap();
            panic!("GET did not return");
        }
        match listener.accept() {
            Ok((socket, _)) => {
                requests += 1;
                socket
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut lines = BufReader::new(&socket).lines();
                assert_eq!(lines.next().unwrap().unwrap(), "GET /reading HTTP/1.1");
                while !lines.next().unwrap().unwrap().is_empty() {}
                respond(socket);
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                if child.try_wait().unwrap().is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(e) => panic!("{e}"),
        }
    }
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success(), "{result:?}");
    assert!(result.stderr.is_empty());
    assert_eq!(requests, 1);
    String::from_utf8(result.stdout)
        .unwrap()
        .lines()
        .map(|s| s.parse().unwrap())
        .collect()
}

#[test]
fn get_shares_one_deadline_across_headers_and_body() {
    let dir = build();
    let result = fetch_with(&dir.path().join("app"), 128, 600_000_000, |mut socket| {
        std::thread::sleep(Duration::from_millis(400));
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nX")
            .unwrap();
        std::thread::sleep(Duration::from_millis(400));
        let _ = socket.write_all(b"Y");
    });
    assert_eq!(result, [0, 200, 1, 0, 0, 0, 1, 0, 88, 0, 0, 0, 0]);
}

#[test]
fn get_rejects_task_recording_and_replay_before_connecting() {
    let dir = build_with("#define GILT_TASK_TRACE 64\n", "");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    for mode in ["GILT_TASK_RECORD", "GILT_TASK_REPLAY"] {
        let result = Command::new(dir.path().join("app"))
            .env(mode, dir.path().join("trace"))
            .arg(format!("http://{}/reading", listener.local_addr().unwrap()))
            .args(["4", "128", "500", "2000000000"])
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(3), "{mode}");
        assert_eq!(
            result.stderr,
            b"gilt: task tracing does not support std.v1.http\n"
        );
        assert!(result.stdout.is_empty());
        assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    }
}

#[test]
fn get_bounds_headers_decoded_bytes_and_elapsed_time() {
    let dir = build();
    let app = dir.path().join("app");
    let gzip = b"HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\n\r\n\
        \x1f\x8b\x08\x00\x00\x00\x00\x00\x00\xffstttt\x04\x00\tQ\xf8\x19\x05\x00\x00\x00";
    let large = fetch(&app, gzip, 128, false);
    assert_eq!(large, [0, 200, 4, 0, 0, 0, 0, 1, 65, 65, 65, 65, 0]);
    let headers = fetch(
        &app,
        b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\nX",
        37,
        false,
    );
    assert_eq!(headers[..8], [0, 200, 0, 0, 0, 0, 0, 1]);
    for (response, status, count) in [
        (&b""[..], 0, 0),
        (b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nX", 200, 1),
    ] {
        let stalled = fetch(&app, response, 128, true);
        assert_eq!(stalled[..8], [0, status, count, 0, 0, 0, 1, 0]);
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    for limits in [["4", "128", "0", "2000000000"], ["4", "128", "500", "0"]] {
        let result = Command::new(&app)
            .arg(format!("http://{}/reading", listener.local_addr().unwrap()))
            .args(limits)
            .output()
            .unwrap();
        assert!(result.status.success());
        assert_eq!(result.stdout, b"0\n0\n0\n0\n0\n0\n1\n0\n0\n0\n0\n0\n0\n");
        assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    }
}

#[test]
fn get_reports_status_transport_and_decoding_separately() {
    let dir = build();
    let app = dir.path().join("app");
    assert_eq!(
        fetch(
            &app,
            b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nA\0\xff\n",
            38,
            false,
        ),
        [1, 200, 4, 0, 0, 0, 0, 0, 65, 0, 255, 10, 0]
    );
    for (response, expected) in [
        (
            &b"HTTP/1.1 503 Busy\r\nContent-Length: 1\r\n\r\nX"[..],
            [0, 503, 1, 1, 0, 0, 0, 0],
        ),
        (
            b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nX",
            [0, 200, 1, 0, 1, 0, 0, 0],
        ),
        (b"not HTTP\r\n\r\n", [0, 0, 0, 0, 0, 1, 0, 0]),
        (
            b"HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\n\r\nbroken",
            [0, 200, 0, 0, 0, 1, 0, 0],
        ),
    ] {
        assert_eq!(fetch(&app, response, 128, false)[..8], expected);
    }
}

#[test]
fn get_requires_an_import_a_fixed_buffer_and_a_deadline() {
    for (old, new, expected) in [
        ("import std.v1.http;", "", "import std.v1.http"),
        ("http.get(1", "http.get(0", "starting at 1"),
        ("bytes data", "let data", "fixed bytes array"),
        ("arg(4),end", "arg(4),500", "expected a deadline"),
        ("r.status_error", "r.write", "http outcome"),
        ("let r=http.get", "assert(http.get", "pure expression"),
        ("let r=http.get", "scope { let r=http.get", "task scopes"),
    ] {
        let err = gilt::runtime::emit(&SOURCE.replace(old, new)).unwrap_err();
        assert!(err.message.contains(expected), "{err:?}");
    }
    for target in ["direct", "web", "wasm"] {
        let err = gilt::runtime::unsupported_output(SOURCE, target).unwrap();
        assert_eq!(&SOURCE[err.start..err.end], "http");
    }
    let unused = gilt::runtime::compile("program { import std.v1.http; }", false, None).unwrap();
    assert!(unused.required_services.is_empty());
    assert!(!unused.code.contains("curl/curl.h"));
}
