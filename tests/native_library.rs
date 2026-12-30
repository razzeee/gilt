#![cfg(target_os = "linux")]

use gilt::baseline::hash;
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

const WRAPPER: &str = "
runtime transform(src,dst,n,cap,op,space,result) {
    let h = native.open(space);
    if h.ok {
        let r = native.step(h,op,src,1,n,dst,1,cap);
        result = r.status;
        if r.ok { assert(r.count==2 && r.value==42); }
        let done = native.close(h);
        assert(done.ok==r.ok);
    } else { result = h.status; }
}";

fn fixture() -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let package = root.join("shift");
    fs::create_dir(&package).unwrap();
    fs::write(
        package.join("shift.c"),
        "unsigned char shift(unsigned char x) { return x+1; }",
    )
    .unwrap();
    assert!(
        Command::new("gcc")
            .current_dir(&package)
            .args(["-shared", "-fPIC", "shift.c", "-o", "libshift.so"])
            .status()
            .unwrap()
            .success()
    );
    let adapter = r#"
extern uint8_t shift(uint8_t);
GiltStatus gilt_open(void *arena, uint64_t size) {
    *(uint8_t *)arena=42;
    return size<2 ? GILT_LIMIT : GILT_OK;
}
GiltResult gilt_step(void *arena, uint32_t op, const uint8_t *in, uint64_t n, uint8_t *out, uint64_t cap) {
    if (op==99) return (GiltResult){GILT_OK,cap+1,0};
    if (n>cap) return (GiltResult){GILT_SHORT};
    for (uint64_t i=0;i<n;i++) out[i]=shift(in[i]);
    return (GiltResult){GILT_OK,n,*(uint8_t *)arena};
}

void gilt_close(void *arena) { fputs("closed\n",stderr); }
"#;
    fs::write(package.join("adapter.c"), adapter).unwrap();
    fs::write(package.join("bytes.gilt"), WRAPPER).unwrap();
    let manifest=json!({"edition":1,"sources":["."],"package":{"name":"shift","version":"1.0.0",
        "exports":[{"module":"bytes","symbols":["transform"]}]},
        "native":{"target":"linux-c","services":["native"],"abi":"bytes-v1","max_bytes":64,
        "adapter":"adapter.c","adapter_sha256":hash(adapter),
        "library":"libshift.so","library_sha256":hash(fs::read(package.join("libshift.so")).unwrap())}}).to_string();
    fs::write(package.join("gilt.json"), &manifest).unwrap();
    fs::write(
        root.join("gilt.json"),
        json!({"edition":1,"sources":["main.gilt"],
        "dependencies":[{"name":"shift","path":"shift"}],"trusted_native":{"shift":hash(manifest)}})
        .to_string(),
    )
    .unwrap();
    fs::write(
        root.join("main.gilt"),
        "program { import shift.bytes.transform;
        bytes a[3]; bytes b[3]; a[1]=0; a[2]=254; let status=99;
        let n=arg(1); let cap=arg(2); let op=arg(3); let space=arg(4);
        transform(a,b,n,cap,op,space,status);
        print(status); print(b[0]); print(b[1]); print(b[2]);
    }",
    )
    .unwrap();
    temp
}

fn invoke(root: &Path, args: &[&str], ok: bool) -> String {
    let run = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(root)
        .args(["runtime", "main.gilt"])
        .args(args)
        .output()
        .unwrap();
    assert_eq!(run.status.success(), ok, "{run:?}");
    String::from_utf8(if ok { run.stdout } else { run.stderr }).unwrap()
}

#[test]
fn borrowed_ranges_and_reviewed_binding() {
    let temp = fixture();
    let root = temp.path();
    let build: Value = serde_json::from_str(&invoke(root, &["--out", "first"], true)).unwrap();
    let binding = &build["dependency_graph"]["packages"]["shift"]["native"];
    assert_eq!(binding["target"], "linux-c");
    assert_eq!(binding["services"], json!(["native"]));
    assert_eq!(
        binding["effects"]["step"],
        json!([
            "read_input",
            "write_output",
            "mutate_owner",
            "close_on_failure"
        ])
    );
    assert_eq!(binding["max_bytes"], 64);
    let check: Value = serde_json::from_str(&invoke(root, &["--check"], true)).unwrap();
    assert_eq!(check["dependency_graph"], build["dependency_graph"]);
    assert_eq!(
        binding["signatures"]["step"],
        "handle,u32,input,output -> status,u64,u64"
    );
    for (file, key) in [
        ("adapter.c", "adapter_sha256"),
        ("libshift.so", "library_sha256"),
    ] {
        assert_eq!(
            binding[key],
            hash(fs::read(root.join("shift").join(file)).unwrap())
        );
    }
    assert_eq!(build["required_services"], json!(["native", "stdout"]));
    let trace = Command::new("gcc")
        .current_dir(root)
        .args(["-DGILT_TASK_TRACE=1", "-fsyntax-only", "first/program.c"])
        .output()
        .unwrap();
    assert!(!trace.status.success());
    assert!(
        String::from_utf8_lossy(&trace.stderr)
            .contains("local packages do not support task tracing")
    );
    invoke(
        root,
        &["--review", "first/build.json", "--out", "second"],
        true,
    );
    fs::remove_dir_all(root.join("shift")).unwrap();
    let run = Command::new(root.join("second/program"))
        .args(["2", "2", "4294967295", "64"])
        .output()
        .unwrap();
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"0\n0\n1\n255\n");
    assert_eq!(run.stderr, b"closed\n");
}

#[test]
fn rejected_ranges_and_failed_initialization_release_the_owner() {
    let temp = fixture();
    let root = temp.path();
    invoke(root, &["--out", "first"], true);
    for (args, status, cleanup) in [
        (["3", "2", "1", "2"], 3, true),
        (["2", "3", "1", "2"], 3, true),
        (["2", "1", "1", "2"], 4, true),
        (["2", "2", "4294967296", "2"], 3, true),
        (["2", "2", "99", "2"], 6, true),
        (["2", "2", "1", "1"], 3, true),
        (["2", "2", "1", "65"], 3, false),
        (["2", "2", "1", "0"], 3, false),
    ] {
        let run = Command::new(root.join("first/program"))
            .args(args)
            .output()
            .unwrap();
        assert!(run.status.success(), "{args:?} {run:?}");
        assert_eq!(run.stdout, format!("{status}\n0\n0\n0\n").as_bytes());
        assert_eq!(run.stderr, if cleanup { "closed\n" } else { "" }.as_bytes());
    }
}

#[test]
fn closed_handles_cannot_reach_a_new_owner_and_exit_cleans_up() {
    let temp = fixture();
    let root = temp.path();
    fs::write(
        root.join("shift/bytes.gilt"),
        "runtime transform(src,dst,n,cap,op,space,result) {
        let h=native.open(2); assert(h.ok);
        let busy=native.open(2); assert(busy.status==3);
        let done=native.close(h); assert(done.ok);
        let next=native.open(2); assert(next.ok);
        let r=native.step(h,op,src,1,n,dst,1,cap);
        assert(r.status==5);
        let again=native.close(h); assert(again.status==5);
        let success=native.step(next,op,src,1,n,dst,1,cap);
        assert(success.ok);
        assert(space==2);
    }",
    )
    .unwrap();
    invoke(root, &["--out", "first"], true);
    for space in ["2", "3"] {
        let run = Command::new(root.join("first/program"))
            .args(["2", "2", "1", space])
            .output()
            .unwrap();
        assert_eq!(run.status.success(), space == "2", "{run:?}");
        assert_eq!(
            String::from_utf8(run.stderr)
                .unwrap()
                .matches("closed\n")
                .count(),
            2
        );
    }
}

#[test]
fn only_declared_package_runtime_blocks_can_call_the_adapter() {
    let temp = fixture();
    let root = temp.path();
    for (source, reason) in [
        (
            WRAPPER.replace("native.open", "native.dlsym"),
            "expected native.open",
        ),
        (WRAPPER.replace("h.ok", "h.pointer"), "native owner outcome"),
        (
            WRAPPER.replace("native.close(h)", "native.close(space)"),
            "native.open owner",
        ),
        (WRAPPER.replace("n,dst,1", "n,src,1"), "distinct arrays"),
        (
            WRAPPER.replace("native.open(space)", "native.open(space,op)"),
            "expected `)`",
        ),
        ("fn transform(x:u8)->u8 { native.open(x) }".into(), "pure"),
    ] {
        fs::write(root.join("shift/bytes.gilt"), source).unwrap();
        let err = invoke(root, &["--out", "bad"], false);
        assert!(err.contains(reason), "{err}");
        assert!(!root.join("bad").exists());
    }
    fs::write(root.join("shift/bytes.gilt"), WRAPPER).unwrap();
    for call in ["native.open(2)", "pkgnative.open(2)"] {
        fs::write(
            root.join("main.gilt"),
            format!("program {{ import shift.bytes.transform; let h={call}; }}"),
        )
        .unwrap();
        assert!(invoke(root, &["--check"], false).contains("native"));
    }
}

#[test]
fn dependency_pins_and_unsupported_modes_fail_before_publication() {
    let temp = fixture();
    let root = temp.path();
    for args in [
        &["--verify", "--out", "bad"][..],
        &["--backend", "direct", "--out", "bad"],
        &["--emit", "module", "--out", "bad"],
        &["--emit", "sharedlib", "--out", "bad"],
    ] {
        assert!(invoke(root, args, false).contains("Linux native C runtime"));
    }
    let app = root.join("gilt.json");
    let approved = fs::read(&app).unwrap();
    let mut untrusted: Value = serde_json::from_slice(&approved).unwrap();
    untrusted["trusted_native"] = json!({});
    fs::write(&app, untrusted.to_string()).unwrap();
    assert!(invoke(root, &["--check"], false).contains("trusted_native"));
    fs::write(&app, approved).unwrap();
    invoke(root, &["--out", "first"], true);
    let review = ["--review", "first/build.json", "--out", "bad"];
    for file in ["adapter.c", "libshift.so"] {
        let path = root.join("shift").join(file);
        let original = fs::read(&path).unwrap();
        fs::remove_file(&path).unwrap();
        assert!(invoke(root, &review, false).contains(file));
        fs::write(&path, b"changed").unwrap();
        assert!(invoke(root, &review, false).contains("SHA-256 mismatch"));
        fs::write(path, original).unwrap();
    }
    let manifest = root.join("shift/gilt.json");
    let original = fs::read(&manifest).unwrap();
    let mut declaration: Value = serde_json::from_slice(&original).unwrap();
    for key in [
        "symbol", "linker", "compiler", "variadic", "callback", "pointer",
    ] {
        declaration["native"][key] = json!("unsupported");
        fs::write(&manifest, declaration.to_string()).unwrap();
        assert!(invoke(root, &review, false).contains("unknown field"));
        declaration["native"].as_object_mut().unwrap().remove(key);
    }
    fs::write(&manifest, original).unwrap();
    fs::write(
        root.join("shift/bytes.gilt"),
        WRAPPER.replace("op,src", "0,src"),
    )
    .unwrap();
    assert!(invoke(root, &review, false).contains("review mismatch in dependency_graph"));
    assert!(!root.join("bad").exists());
    fs::remove_dir_all(root.join("shift")).unwrap();
    fs::write(root.join("main.gilt"), "program { print(42); }").unwrap();
    invoke(root, &["--out", "plain"], true);
    assert!(!root.join("plain/libshift.so").exists());
}

#[test]
fn incompatible_library_prevents_publication_even_with_valid_pins() {
    for (flags, reason) in [
        (&["-shared", "-Wl,-soname,libother.so"][..], "SONAME"),
        (&["-c"], "ELF shared library"),
    ] {
        let temp = fixture();
        let root = temp.path();
        let package = root.join("shift");
        assert!(
            Command::new("gcc")
                .current_dir(&package)
                .args(flags)
                .args(["-fPIC", "shift.c", "-o", "libshift.so"])
                .status()
                .unwrap()
                .success()
        );
        let manifest = package.join("gilt.json");
        let mut m: Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
        m["native"]["library_sha256"] = hash(fs::read(package.join("libshift.so")).unwrap()).into();
        fs::write(&manifest, m.to_string()).unwrap();
        let app = root.join("gilt.json");
        let mut a: Value = serde_json::from_slice(&fs::read(&app).unwrap()).unwrap();
        a["trusted_native"]["shift"] = hash(m.to_string()).into();
        fs::write(app, a.to_string()).unwrap();
        assert!(invoke(root, &["--out", "bad"], false).contains(reason));
        assert!(!root.join("bad").exists());
    }
}

#[test]
fn native_arena_and_destination_store_share_the_reviewed_budget() {
    for constructor in ["create", "memfd"] {
        check_store_budget(constructor);
    }
}

fn check_store_budget(constructor: &str) {
    let temp = fixture();
    let root = temp.path();
    fs::write(
        root.join("main.gilt"),
        "program { import shift.bytes.transform; import std.v1.store;
        bytes a[3]; bytes b[3]; let n=2; let cap=2; let op=0; let space=2; let status=99;
        let frame=store.create(4); assert(frame.ok);
        transform(a,b,n,cap,op,space,status);
        assert(status==0);
        let saved=store.append(frame,b,1,2); assert(saved.ok);
    }"
        .replace("store.create", &format!("store.{constructor}")),
    )
    .unwrap();
    let report: Value = serde_json::from_str(&invoke(root, &["--out", "first"], true)).unwrap();
    assert_eq!(report["io_limits"]["allocations"], 2);
    assert_eq!(report["io_limits"]["handles"], 2);
    let run = Command::new(root.join("first/program")).output().unwrap();
    assert!(run.status.success(), "{run:?}");
}
