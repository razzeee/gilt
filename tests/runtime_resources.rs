#![cfg(target_os = "linux")]

use std::{
    fs,
    io::{BufRead, BufReader, ErrorKind, Write},
    net::TcpListener,
    process::Command,
    time::{Duration, Instant},
};

#[test]
fn file_and_http_requests_release_their_budgets() {
    let dir = std::env::temp_dir().join(format!("gilt-io-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let source = format!(
        "#define GILT_STREAM_FILE_READ\n#define GILT_STREAM_FILE_REPLACE\n\
         #define GILT_STREAM_HTTP\n#define GILT_MONOTONIC_CLOCK\n\
         #define GILT_IO_PENDING_BYTES 42\n\
         {}\n{}\nreturn exercise();\n}}\n",
        include_str!("fixtures/resource_host.c"),
        include_str!("../src/runtime.c").replace(
            "int main(",
            &format!(
                "{}\n{}\nint main(",
                include_str!("../src/runtime/http.c"),
                include_str!("fixtures/runtime_resources.c")
            )
        )
    );
    fs::write(dir.join("app.c"), source).unwrap();
    fs::write(dir.join("input"), b"abcd").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    for (handles, allocations, transfers) in [(0, 1, 1), (1, 1, 1), (2, 0, 1), (2, 1, 2), (2, 1, 1)]
    {
        let build = Command::new("gcc")
            .current_dir(&dir)
            .arg(format!("-DGILT_IO_HANDLES={handles}"))
            .arg(format!("-DGILT_IO_ALLOCATIONS={allocations}"))
            .arg(format!("-DGILT_IO_TRANSFERS={transfers}"))
            .args(["app.c", "-lcurl"])
            .status()
            .unwrap();
        assert!(build.success());
        if (handles, allocations, transfers) == (2, 1, 1) {
            break;
        }
        let result = Command::new("./a.out")
            .current_dir(&dir)
            .args(["input", "report", &url])
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
        assert!(!dir.join("report").exists());
    }
    let server = std::thread::spawn(move || {
        let start = Instant::now();
        for _ in 0..4 {
            for body in ["X", "abcd"] {
                let mut socket = loop {
                    assert!(start.elapsed() < Duration::from_secs(10));
                    match listener.accept() {
                        Ok((socket, _)) => break socket,
                        Err(e) if e.kind() == ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(1))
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
                write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\n{body}").unwrap();
            }
        }
    });
    let result = Command::new("./a.out")
        .current_dir(&dir)
        .args(["input", "report", &url])
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    server.join().unwrap();
    assert_eq!(fs::read(dir.join("report")).unwrap().len(), 42);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 4);
    fs::remove_dir_all(dir).unwrap();
}
