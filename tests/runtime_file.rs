use std::{fs, process::Command};

#[test]
fn file_reads_require_an_explicit_native_effect_and_a_byte_destination() {
    let source = "program { import std.v1.file; bytes b[1]; let r=file.read(1,b,1); }";
    assert!(
        gilt::runtime::verify(source)
            .unwrap_err()
            .message
            .contains("file input")
    );
    for target in ["direct", "web", "wasm"] {
        let error = gilt::runtime::unsupported_output(source, target).unwrap();
        assert!(error.message.contains("std.v1.file"));
        assert_eq!(&source[error.start..error.end], "file");
    }
    for (body, expected) in [
        ("bytes b[1]; let r=file.read(1,b,1);", "import std.v1.file"),
        (
            "import std.v1.file; bytes b[1]; let r=file.read(0,b,1);",
            "starting at 1",
        ),
        (
            "import std.v1.file; bytes b[1]; assert(file.read(1,b,1));",
            "pure expression",
        ),
        (
            "import std.v1.file; bytes b[1]; scope { let r=file.read(1,b,1); }",
            "task scopes",
        ),
        (
            "import std.v1.file; let a[1]; let r=file.read(1,a,1);",
            "bytes array",
        ),
        (
            "import std.v1.file; bytes b[1]; let r=file.read(1,b,1); assert(r.stdout);",
            "file outcome",
        ),
        (
            "import std.v1.stream; let r=stream.flush(); assert(r.missing);",
            "stream outcome",
        ),
    ] {
        let error = gilt::runtime::emit(&format!("program {{ {body} }}")).unwrap_err();
        assert!(error.message.contains(expected), "{body}: {error:?}");
    }
}

#[test]
#[cfg(target_os = "linux")]
fn file_handles_are_released_before_early_return_and_tracing_prevents_open() {
    let c = gilt::runtime::emit(
        "program {
            import std.v1.file;
            bytes data[4];
            let denied=file.read(1,data,4);
            assert(denied.open && denied.permission_denied && denied.count==0);
            let full=file.read(1,data,4);
            assert(full.ok && full.count==4);
            let large=file.read(1,data,1);
            assert(large.size_limit && large.count==1);
            let failed=file.read(1,data,4);
            assert(failed.close && failed.host_error && failed.count==4);
            data[0]=0;
            data[1]=0;
            let partial=file.read(1,data,4);
            if partial.interrupted {
                assert(partial.read && partial.count==2 && partial.offset==2);
                emit(data[0]); emit(data[1]);
                return;
            }
            assert(0);
        }",
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.c"), c).unwrap();
    fs::write(dir.path().join("config"), b"abcd").unwrap();
    fs::write(
        dir.path().join("host.c"),
        r#"
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <stdlib.h>
#include <unistd.h>
static int initial, calls, reads;
static int handles(void) {
    DIR *dir=opendir("/proc/self/fd");
    if(!dir) _exit(10);
    int count=0;
    while(readdir(dir)) count++;
    if(closedir(dir)) _exit(11);
    return count;
}
int __real_main(int, char **);
int __wrap_main(int argc, char **argv) {
    initial=handles();
    int code=__real_main(argc,argv);
    if(handles()!=initial || calls!=5) return 12;
    return code;
}
int __real_open(const char *, int, ...);
int __wrap_open(const char *path, int flags, ...) {
    if(getenv("GILT_TASK_RECORD") || getenv("GILT_TASK_REPLAY")) _exit(13);
    if(handles()!=initial || (flags&O_ACCMODE)!=O_RDONLY) _exit(14);
    if(++calls==1) { errno=EACCES; return -1; }
    return __real_open(path,flags);
}
ssize_t __real_read(int, void *, size_t);
ssize_t __wrap_read(int fd, void *p, size_t n) {
    if(handles()!=initial+1) _exit(15);
    if(calls==5) {
        if(reads++) { errno=EINTR; return -1; }
        n=2;
    }
    return __real_read(fd,p,n);
}
int __real_close(int);
int __wrap_close(int fd) {
    int code=__real_close(fd);
    if(calls==4) { errno=EIO; return -1; }
    return code;
}
"#,
    )
    .unwrap();
    assert!(
        Command::new("gcc")
            .current_dir(dir.path())
            .args([
                "-DGILT_TASK_TRACE=64",
                "app.c",
                "host.c",
                "-Wl,--wrap=main,--wrap=open,--wrap=read,--wrap=close"
            ])
            .status()
            .unwrap()
            .success()
    );
    let mut command = Command::new(dir.path().join("a.out"));
    command.current_dir(dir.path()).arg("config");
    let result = command.output().unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"ab");
    assert!(result.stderr.is_empty());
    for mode in ["GILT_TASK_RECORD", "GILT_TASK_REPLAY"] {
        let result = command.env(mode, "events").output().unwrap();
        command.env_remove(mode);
        assert_eq!(result.status.code(), Some(3), "{result:?}");
        assert_eq!(
            result.stderr,
            b"gilt: task tracing does not support file input\n"
        );
        assert!(result.stdout.is_empty());
        assert!(!dir.path().join("events").exists());
    }
}

#[test]
fn read_only_files_distinguish_eof_at_the_limit_from_overflow() {
    let program = gilt::runtime::compile(
        "program {
            import std.v1.file;
            bytes data[3];
            let r=file.read(2,data,arg(1));
            if r.ok {
                emit(65);
            } else {
                if r.missing { emit(77); } else { assert(r.size_limit); emit(83); }
            }
            emit(r.count);
            assert(r.offset==r.count);
            if r.count==3 { emit(data[0]); emit(data[1]); emit(data[2]); }
        }",
        false,
        None,
    )
    .unwrap();
    assert_eq!(program.imports, ["std.v1.file"]);
    assert_eq!(program.required_services, ["file_read"]);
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
    for (bytes, limit, expected) in [
        (None, "3", b"M\0".as_slice()),
        (Some(b"".as_slice()), "0", b"A\0"),
        (Some(b""), "3", b"A\0"),
        (Some(b"\0\xffB"), "3", b"A\x03\0\xffB"),
        (Some(b"\0\xffBC"), "3", b"S\x03\0\xffB"),
        (Some(b"abc"), "0", b"S\0"),
        (Some(b"abc"), "2", b"S\x02"),
        (Some(b"abc"), "4", b"S\0"),
    ] {
        if let Some(bytes) = bytes {
            fs::write(dir.path().join("private config"), bytes).unwrap();
        }
        let result = Command::new(dir.path().join("a.out"))
            .current_dir(dir.path())
            .args([limit, "private config"])
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        assert!(result.stderr.is_empty());
        assert_eq!(result.stdout, expected);
    }
}
