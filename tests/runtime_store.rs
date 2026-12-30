#![cfg(target_os = "linux")]

use std::{fs, process::Command};

fn run(body: &str, flags: &[&str]) -> Vec<u8> {
    let source = format!("program {{ import std.v1.store; import std.v1.stream; {body} }}");
    let program = gilt::runtime::compile(&source, false, None).unwrap();
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.c"), program.code).unwrap();
    assert!(
        Command::new("gcc")
            .current_dir(dir.path())
            .args(flags)
            .arg("app.c")
            .status()
            .unwrap()
            .success()
    );
    let output = Command::new(dir.path().join("a.out")).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    output.stdout
}

#[test]
fn memory_file_errors_preserve_committed_bytes_and_release_failed_seals() {
    let c = gilt::runtime::emit(
        "program { import std.v1.store; import std.v1.stream;
         let bad=store.memfd(70000); assert(bad.host_error);
         let b=store.memfd(70000); assert(b.ok);
         let h=store.hex(b,255); assert(h.ok);
         let n=store.decimal(b,123); assert(n.ok);
         bytes block[65536];
         let failed=store.append(b,block,0,65536);
         assert(failed.host_error && failed.count==5);
         let sealed=store.seal(b); assert(sealed.ok && sealed.count==5);
         let out=stream.write(b,0,5); assert(out.ok);
         let done=store.release(b); assert(done.ok);
         let i=0;
         while i<2 {
             let lost=store.memfd(70000); assert(lost.ok);
             let added=store.hex(lost,1); assert(added.ok);
             let end=store.seal(lost); assert(end.host_error && end.count==2);
             let retry=store.seal(lost); assert(retry.invalid_state);
             let read=stream.write(lost,0,1); assert(read.invalid_state);
             i=i+1;
         }
         let next=store.memfd(70000); assert(next.ok);
         let end=store.seal(next); assert(end.ok); }",
    )
    .unwrap();
    let prefix = r#"
#define _GNU_SOURCE
#include <sys/mman.h>
#include <fcntl.h>
#include <unistd.h>
#include <errno.h>
#include <stdlib.h>
static int opens,writes,last=-1;
static int open_file(const char *name,unsigned flags) {
    if(!opens++) return -1;
    if(last>=0 && fcntl(last,F_GETFD)!=-1) abort();
    last=memfd_create(name,flags);
    if(opens==4 && fcntl(last,F_ADD_SEALS,F_SEAL_SEAL)) abort();
    return last;
}
static ssize_t put(int fd,const void *p,size_t size,off_t pos) {
    switch(++writes) {
        case 1: if(size!=5 || pos) abort(); return pwrite(fd,p,2,pos);
        case 2: case 4: errno=ENOSPC; return -1;
        case 3: if(size!=5 || pos) abort(); break;
        case 5: break;
        default: abort();
    }
    return pwrite(fd,p,size,pos);
}
#define memfd_create open_file
#define pwrite put
"#;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.c");
    let exe = dir.path().join("app");
    fs::write(&path, format!("{prefix}{c}")).unwrap();
    gilt::native::compile_runtime(&path, &exe, &dir.path().join("log")).unwrap();
    let output = Command::new(exe).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"ff123");
}

#[test]
fn memory_file_reserves_buffer_and_transfer_space() {
    run(
        "let large=store.memfd(65537); assert(large.size_limit);
         let b=store.memfd(65536); assert(b.ok);
         let h=store.hex(b,10); assert(h.ok);
         let end=store.seal(b); assert(end.size_limit);
         let read=stream.write(b,0,1); assert(read.invalid_state);
         let next=store.memfd(65536); assert(next.ok);",
        &["-DGILT_IO_PENDING_BYTES=131072", "-DGILT_IO_TRANSFERS=0"],
    );
}

#[test]
fn memory_file_replays_ranges_across_buffer_boundaries() {
    let bytes = run(
        "let b=store.memfd(131080); assert(b.ok);
         let i=0;
         while i<65540 { let h=store.hex(b,i%256); assert(h.ok); i=i+1; }
         let end=store.seal(b); assert(end.ok && end.count==131080);
         let out=stream.write(b,1,131078);
         assert(out.ok && out.count==131078 && out.offset==131079);
         let again=stream.write(b,65534,6); assert(again.ok);",
        &[],
    );
    let mut expected = (0..65540)
        .map(|i| format!("{:02x}", i % 256))
        .collect::<String>();
    expected.pop();
    expected.push_str("ff0001");
    assert_eq!(bytes, &expected.as_bytes()[1..]);
}

#[test]
fn sealed_message_replays_exact_bytes() {
    let bytes = run(
        "bytes input[4]; input[1]=255;
         let b=store.create(535); assert(b.ok);
         let prefix=store.append(b,input,1,2); assert(prefix.ok);
         let zero=store.decimal(b,0); assert(zero.ok);
         let max=store.decimal(b,18446744073709551615); assert(max.ok);
         let i=0;
         while i<256 { let h=store.hex(b,i); assert(h.ok); i=i+1; }
         let end=store.seal(b); assert(end.ok && end.count==535);
         let first=stream.write(b,0,end.count); assert(first.ok);
         let again=stream.write(b,0,end.count); assert(again.ok);
         let done=store.release(b); assert(done.ok);",
        &[],
    );
    let mut expected = b"\xff\x00018446744073709551615".to_vec();
    for i in 0..256 {
        expected.extend(format!("{i:02x}").bytes());
    }
    assert_eq!(bytes, expected.repeat(2));
}

#[test]
fn rejected_appends_preserve_the_prefix_and_owner() {
    let bytes = run(
        "bytes input[2]; input[0]=65; input[1]=66;
         let b=store.create(3); assert(b.ok);
         let invalid=store.hex(b,256); assert(invalid.size_limit && invalid.count==0);
         let first=store.append(b,input,0,2); assert(first.ok);
         let early=stream.write(b,0,1); assert(early.invalid_state);
         let beyond=store.append(b,input,18446744073709551615,1);
         let wrap=store.append(b,input,1,18446744073709551615);
         let big=store.decimal(b,10);
         let wide=store.hex(b,256);
         let full=store.append(b,input,0,2);
         assert(beyond.size_limit && wrap.size_limit && big.size_limit && wide.size_limit && full.size_limit);
         assert(beyond.count==2 && wrap.count==2 && big.count==2 && wide.count==2 && full.count==2);
         let last=store.decimal(b,3); assert(last.ok && last.count==3);
         let empty=store.append(b,input,2,0); assert(empty.ok);
         let end=store.seal(b); assert(end.ok);
         let late=store.append(b,input,0,0); assert(late.invalid_state && late.count==3);
         let bad=stream.write(b,2,18446744073709551615); assert(bad.size_limit);
         let part=stream.write(b,1,2); assert(part.ok && part.offset==3);
         let all=stream.write(b,0,3); assert(all.ok);
         let done=store.release(b); assert(done.ok);
         let dead=store.decimal(b,1); assert(dead.invalid_state);
         let stale=stream.write(b,0,1); assert(stale.invalid_state);
         let twice=store.release(b); assert(twice.invalid_state);", &[]);
    assert_eq!(bytes, b"B3AB3");
}

#[test]
fn limits_cover_live_storage_and_pending_writes() {
    let bytes = run(
        "let i=0;
         while i<3 {
             let empty=store.create(0); assert(empty.ok);
             let sealed=store.seal(empty); assert(sealed.ok && sealed.count==0);
             let out=stream.write(empty,0,0); assert(out.ok && out.count==0);
             i=i+1;
         }
         let huge=store.create(4); assert(huge.size_limit);
         let b=store.create(2); assert(b.ok);
         let other=store.create(1); assert(other.size_limit);
         let pair=store.hex(b,10); assert(pair.ok);
         let end=store.seal(b); assert(end.ok);
         let blocked=stream.write(b,0,2); assert(blocked.size_limit && blocked.count==0);
         let one=stream.write(b,1,1); assert(one.ok);
         let done=store.release(b); assert(done.ok);
         let next=store.create(3); assert(next.ok);",
        &["-DGILT_IO_PENDING_BYTES=3"],
    );
    assert_eq!(bytes, b"a");
    for flag in ["-DGILT_IO_ALLOCATIONS=0", "-DGILT_IO_HANDLES=0"] {
        run("let b=store.create(1); assert(b.size_limit);", &[flag]);
    }
    run(
        "let b=store.create(1); assert(b.ok); let s=store.seal(b);
         let w=stream.write(b,0,0); assert(w.size_limit);",
        &["-DGILT_IO_TRANSFERS=0"],
    );
}

#[test]
fn owners_cannot_be_forged_copied_or_written_as_scalars() {
    assert!(
        gilt::runtime::compile("program { import std.v1.store; let b=store.", false, None).is_err()
    );
    for body in [
        "let alias=b;",
        "let alias=move(b);",
        "b=1;",
        "let n=1; let sealed=store.seal(n);",
        "let sealed=store.seal(b); let done=store.release(sealed);",
        "let r=stream.read(b,0,1);",
        "scope { let sealed=store.seal(b); }",
        "assert(store.seal(b));",
    ] {
        let source = format!(
            "program {{ import std.v1.store; import std.v1.stream; let b=store.create(1); {body} }}"
        );
        assert!(
            gilt::runtime::compile(&source, false, None).is_err(),
            "{body}"
        );
    }
}

#[test]
fn review_pins_store_use_and_rejects_unsupported_builds() {
    check_review("create", serde_json::json!(["store"]));
    check_review("memfd", serde_json::json!(["memfd", "store"]));
}

fn check_review(operation: &str, services: serde_json::Value) {
    let dir = tempfile::tempdir().unwrap();
    let source =
        &format!("program {{ import std.v1.store; let b=store.{operation}(1); assert(b.ok); }}");
    fs::write(dir.path().join("app.gilt"), source).unwrap();
    let build = |out: &str, flags: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir.path())
            .args(["runtime", "app.gilt", "--out", out])
            .args(flags)
            .output()
            .unwrap()
    };
    let ok = build("prior", &[]);
    assert!(ok.status.success(), "{ok:?}");
    let mut report: serde_json::Value = serde_json::from_slice(&ok.stdout).unwrap();
    assert_eq!(report["imports"], serde_json::json!(["std.v1.store"]));
    assert_eq!(report["required_services"], services);
    assert_eq!(report["io_limits"]["allocations"], 1);
    assert_eq!(report["io_limits"]["transfers"], 1);
    assert_eq!(report["io_limits"]["pending_bytes"], u64::MAX);
    assert_eq!(report["evidence_kind"], "runtime-checks-only");
    assert!(
        build("checked", &["--review", "prior/build.json"])
            .status
            .success()
    );
    report["required_services"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    fs::write(dir.path().join("changed.json"), report.to_string()).unwrap();
    for (flags, reason) in [
        (&["--review", "changed.json"][..], "required_services"),
        (&["--verify"], "runtime-proof"),
        (&["--backend", "direct"], "std.v1.store"),
        (&["--emit", "module"], "std.v1.store"),
    ] {
        let output = build("bad", flags);
        assert!(
            !output.status.success() && !dir.path().join("bad").exists(),
            "{output:?}"
        );
        assert!(format!("{output:?}").contains(reason), "{output:?}");
    }
    for target in ["web", "wasm", "sharedlib"] {
        assert!(
            gilt::runtime::unsupported_services(source, target)
                .unwrap()
                .message
                .contains("std.v1.store")
        );
    }
    let unused = gilt::runtime::compile("program { import std.v1.store; }", false, None).unwrap();
    assert!(unused.required_services.is_empty());
}

#[test]
fn trace_rejection_precedes_allocation_and_failure_frees_live_storage() {
    let c = gilt::runtime::emit(
        "program { import std.v1.store;
         let bad=store.create(18446744073709551615); assert(bad.size_limit);
         let failed=store.create(1024); assert(failed.host_error);
         let b=store.create(1024); assert(b.ok);
         if arg(1) { return; } assert(0); }",
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.c"), c).unwrap();
    fs::write(
        dir.path().join("observer.c"),
        r#"
#include <stdlib.h>
#include <stdio.h>
void *__real_malloc(size_t);
void __real_free(void *);
static void *live;
void *__wrap_malloc(size_t size) {
    static int refused;
    if(size>=1024 && !refused) {
        refused=1;
        puts("refused");
        return NULL;
    }
    void *p=__real_malloc(size);
    if(size>=1024) {
        live=p;
        puts("allocated");
    }
    return p;
}
void __wrap_free(void *p) {
    if(p && p==live) puts("released");
    __real_free(p);
}
"#,
    )
    .unwrap();
    assert!(
        Command::new("gcc")
            .current_dir(dir.path())
            .args([
                "-DGILT_TASK_TRACE=8",
                "app.c",
                "observer.c",
                "-Wl,--wrap=malloc,--wrap=free"
            ])
            .status()
            .unwrap()
            .success()
    );
    let mut app = Command::new(dir.path().join("a.out"));
    app.current_dir(dir.path());
    for (arg, code) in [("0", 2), ("1", 0)] {
        let exit = Command::new(dir.path().join("a.out"))
            .arg(arg)
            .output()
            .unwrap();
        assert_eq!(exit.status.code(), Some(code));
        assert_eq!(exit.stdout, b"refused\nallocated\nreleased\n");
    }
    for mode in ["GILT_TASK_RECORD", "GILT_TASK_REPLAY"] {
        let traced = app.env(mode, "events").output().unwrap();
        app.env_remove(mode);
        assert_eq!(traced.status.code(), Some(3));
        assert_eq!(
            traced.stderr,
            b"gilt: task tracing does not support std.v1.store\n"
        );
        assert!(traced.stdout.is_empty() && !dir.path().join("events").exists());
    }
}
