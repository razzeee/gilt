use std::{fs, process::Command};

#[test]
fn read_at_advances_across_binary_chunks_without_losing_the_last_byte() {
    let source = "program { import std.v1.file; bytes data[2];
        let pos=0; let more=1;
        while more {
            let r=file.read_at(1,data,pos,2);
            emit(r.ok); emit(r.count); emit(r.offset);
            if r.count>0 { emit(data[0]); }
            if r.count>1 { emit(data[1]); }
            pos=r.offset; more=r.count==2;
        }
        let end=file.read_at(1,data,pos,2); emit(end.ok); emit(end.count); emit(end.offset);
        let bad=file.read_at(1,data,18446744073709551615,2); emit(bad.size_limit);
    }";
    let single = "program { import std.v1.file; bytes data[2]; let r=file.read_at(1,data,0,2); }";
    let error = gilt::runtime::verify(single).unwrap_err();
    assert_eq!(&single[error.start..error.end], "file.read_at(1,data,0,2)");
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.c"),
        gilt::runtime::emit(source).unwrap(),
    )
    .unwrap();
    fs::write(dir.path().join("input"), [0, 255, 42, 128, 65]).unwrap();
    assert!(
        Command::new("gcc")
            .current_dir(dir.path())
            .arg("app.c")
            .status()
            .unwrap()
            .success()
    );
    let result = Command::new(dir.path().join("a.out"))
        .current_dir(dir.path())
        .arg("input")
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(
        result.stdout,
        [1, 2, 2, 0, 255, 1, 2, 4, 42, 128, 1, 1, 5, 65, 1, 0, 5, 1]
    );
}

#[test]
fn create_never_overwrites_and_replace_publishes_only_the_requested_bytes() {
    let source = "program {
        import std.v1.file;
        bytes b[4]; b[0]=0; b[1]=255; b[2]=65; b[3]=66;
        if arg(1)==0 {
            let first=file.create(2,b,4);
            assert(first.ok && first.count==4);
            let duplicate=file.create(2,b,1);
            assert(duplicate.commit && duplicate.exists && duplicate.ok==0);
            let invalid=file.replace(2,b,5);
            assert(invalid.size_limit && invalid.count==0);
            let missing=file.replace(3,b,1);
            assert(missing.open && missing.missing);
            emit(first.ok); emit(first.count); emit(duplicate.commit); emit(duplicate.exists);
            emit(duplicate.ok); emit(invalid.size_limit); emit(invalid.count);
            emit(missing.open); emit(missing.missing);
            return;
        }
        let report=file.replace(2,b,3);
        assert(report.ok && report.offset==3 && report.uncertain==0);
        emit(report.ok); emit(report.offset); emit(report.uncertain);
    }";
    let program = gilt::runtime::compile(source, false, None).unwrap();
    assert_eq!(
        program.required_services,
        ["file_create", "file_replace", "stdout"]
    );
    for target in ["direct", "web", "wasm"] {
        let error = gilt::runtime::unsupported_output(source, target).unwrap();
        assert!(error.message.contains("std.v1.file"));
    }
    let dir = tempfile::tempdir().unwrap();
    let reports = dir.path().join("reports");
    fs::create_dir(&reports).unwrap();
    fs::write(dir.path().join("app.c"), program.code).unwrap();
    assert!(
        Command::new("gcc")
            .current_dir(dir.path())
            .arg("app.c")
            .status()
            .unwrap()
            .success()
    );
    for (mode, expected) in [("0", b"\0\xffAB".as_slice()), ("1", b"\0\xffA")] {
        let result = Command::new(dir.path().join("a.out"))
            .current_dir(dir.path())
            .args([mode, "reports/latest report"])
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        assert_eq!(fs::read(reports.join("latest report")).unwrap(), expected);
        let flags: &[u8] = if mode == "0" {
            &[1, 4, 1, 1, 0, 1, 0, 1, 1]
        } else {
            &[1, 3, 0]
        };
        assert_eq!(result.stdout, flags);
        assert_eq!(fs::read_dir(&reports).unwrap().count(), 1);
    }
}

#[test]
#[cfg(target_os = "linux")]
fn file_output_distinguishes_failed_staging_unknown_publication_and_uncertain_durability() {
    for mode in ["create", "replace"] {
        check_file_output(mode);
    }
}

#[cfg(target_os = "linux")]
fn check_file_output(mode: &str) {
    let source = "program {
            import std.v1.file;
            bytes b[4]; b[0]=65; b[1]=0; b[2]=66; b[3]=255;
            let r=file.MODE(1,b,4);
            assert(r.count==r.offset);
            emit(r.count); emit(r.ok); emit(r.uncertain); emit(r.published);
            emit(r.write); emit(r.flush); emit(r.close); emit(r.commit);
            emit(r.zero_progress); emit(r.interrupted); emit(r.host_error);
        }";
    let c = gilt::runtime::emit(&source.replace("MODE", mode)).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let reports = dir.path().join("reports");
    fs::create_dir(&reports).unwrap();
    let path = reports.join("latest");
    fs::write(dir.path().join("app.c"), c).unwrap();
    fs::write(
        dir.path().join("host.c"),
        r#"
#include <dirent.h>
#include <errno.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>
static int initial, writes, flushed, closed;
static int handles(void) {
    DIR *dir=opendir("/proc/self/fd");
    if(!dir) _exit(10);
    int count=0;
    while(readdir(dir)) count++;
    if(closedir(dir)) _exit(11);
    return count;
}
static int fault(const char *name) { return !strcmp(getenv("FAULT"),name); }
static int fail(void) { errno=EIO; return -1; }
int __real_main(int, char **);
int __wrap_main(int argc, char **argv) {
    initial=handles();
    int code=__real_main(argc,argv);
    if(handles()!=initial || writes!=2) return 12;
    return code;
}
ssize_t __real_write(int, const void *, size_t);
ssize_t __wrap_write(int fd, const void *p, size_t n) {
    if(getenv("GILT_TASK_RECORD") || getenv("GILT_TASK_REPLAY")) _exit(13);
    if(writes++) {
        if(fault("stall")) return 0;
        if(fault("interrupt")) { errno=EINTR; return -1; }
    }
    return __real_write(fd,p,n>2?2:n);
}
static int directory(int fd) {
    struct stat s;
    if(fstat(fd,&s)) _exit(14);
    return S_ISDIR(s.st_mode);
}
int __real_fsync(int);
int __wrap_fsync(int fd) {
    if(directory(fd)) {
        if(fault("directory")) return fail();
    } else {
        if(fault("flush")) return fail();
        flushed=1;
    }
    return __real_fsync(fd);
}
int __real_close(int);
int __wrap_close(int fd) {
    int dir=directory(fd);
    int code=__real_close(fd);
    if(dir && fault("directory_close")) return fail();
    if(!dir) {
        if(fault("close")) return fail();
        closed=1;
    }
    return code;
}
int __real_link(const char *, const char *);
int __wrap_link(const char *src, const char *dst) {
    if(!flushed || !closed || strncmp(src,"reports/",8)) _exit(15);
    if(fault("link")) return fail();
    return __real_link(src,dst);
}
int __real_unlink(const char *);
int __wrap_unlink(const char *path) {
    if(fault("unlink")) return fail();
    return __real_unlink(path);
}
int __real_rename(const char *, const char *);
int __wrap_rename(const char *src, const char *dst) {
    if(!flushed || !closed || strncmp(src,"reports/",8)) _exit(15);
    if(fault("rename")) { errno=ENOSPC; return -1; }
    if(fault("before_rename")) return fail();
    int code=__real_rename(src,dst);
    if(!code && fault("after_rename")) return fail();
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
                "-Wl,--wrap=main,--wrap=write,--wrap=fsync,--wrap=close,--wrap=rename",
                "-Wl,--wrap=link,--wrap=unlink",
            ])
            .status()
            .unwrap()
            .success()
    );
    let mut command = Command::new(dir.path().join("a.out"));
    command.current_dir(dir.path()).arg("reports/latest");
    let old = (mode == "replace").then_some(b"previous".as_slice());
    let new = Some(b"A\0B\xff".as_slice());
    let fields = [
        "ok",
        "uncertain",
        "published",
        "write",
        "flush",
        "close",
        "commit",
        "zero_progress",
        "interrupted",
        "host_error",
    ];
    let mut cases = vec![
        ("stall", 2, "write zero_progress", old),
        ("interrupt", 2, "write interrupted", old),
        ("flush", 4, "flush host_error", old),
        ("close", 4, "close host_error", old),
        ("directory", 4, "uncertain published commit host_error", new),
        (
            "directory_close",
            4,
            "uncertain published close host_error",
            new,
        ),
        ("none", 4, "ok published write", new),
    ];
    if mode == "replace" {
        cases.extend([
            ("rename", 4, "commit host_error", old),
            ("after_rename", 4, "uncertain commit host_error", new),
            ("before_rename", 4, "uncertain commit host_error", old),
        ]);
    } else {
        cases.extend([
            ("link", 4, "commit host_error", old),
            ("unlink", 4, "uncertain published commit host_error", new),
        ]);
    }
    for (fault, count, expected, bytes) in cases {
        if let Some(previous) = old {
            fs::write(&path, previous).unwrap();
        }
        let result = command.env("FAULT", fault).output().unwrap();
        assert!(result.status.success(), "{fault}: {result:?}");
        assert!(result.stderr.is_empty());
        assert_eq!(result.stdout.len(), fields.len() + 1);
        assert_eq!(result.stdout[0], count, "{fault}");
        for (field, flag) in fields.into_iter().zip(&result.stdout[1..]) {
            assert_eq!(
                *flag,
                u8::from(expected.split_whitespace().any(|f| f == field)),
                "{mode} {fault}: {field}"
            );
        }
        if let Some(bytes) = bytes {
            assert_eq!(fs::read(&path).unwrap(), bytes, "{mode} {fault}");
            fs::remove_file(&path).unwrap();
        }
        let mut remaining = fs::read_dir(&reports).unwrap();
        if fault == "unlink" {
            let stage = remaining.next().unwrap().unwrap().path();
            assert_eq!(fs::read(&stage).unwrap(), b"A\0B\xff");
            fs::remove_file(stage).unwrap();
        }
        assert!(remaining.next().is_none(), "{mode} {fault}");
    }
    let Some(old) = old else { return };
    for mode in ["GILT_TASK_RECORD", "GILT_TASK_REPLAY"] {
        fs::write(&path, old).unwrap();
        let result = command.env(mode, "events").output().unwrap();
        command.env_remove(mode);
        assert_eq!(result.status.code(), Some(3), "{result:?}");
        assert_eq!(
            result.stderr,
            b"gilt: task tracing does not support file output\n"
        );
        assert!(!dir.path().join("events").exists());
        assert_eq!(fs::read(&path).unwrap(), old);
    }
}

#[test]
fn file_operations_require_an_explicit_native_effect_and_a_byte_array() {
    for mode in ["create", "replace"] {
        let output =
            format!("program {{ import std.v1.file; bytes b[1]; let r=file.{mode}(1,b,1); }}");
        assert!(
            gilt::runtime::verify(&output)
                .unwrap_err()
                .message
                .contains("file output")
        );
    }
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
                emit(denied.open); emit(denied.permission_denied); emit(denied.count);
                emit(full.ok); emit(full.count); emit(large.size_limit); emit(large.count);
                emit(failed.close); emit(failed.host_error); emit(failed.count);
                emit(partial.interrupted); emit(partial.read); emit(partial.count); emit(partial.offset);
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
    assert_eq!(
        result.stdout,
        [1, 1, 0, 1, 4, 1, 1, 1, 1, 4, 1, 1, 2, 2, b'a', b'b']
    );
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
    assert_eq!(program.required_services, ["file_read", "stdout"]);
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
