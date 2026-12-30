#![cfg(target_os = "linux")]

use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    process::{Command, Stdio},
};

const CONSUMER: &str = r#"program {
    import pixelflut.frame.encode;
    import std.v1.store;
    import std.v1.stream;
    let width = arg(1);
    let height = arg(2);
    let left = arg(3);
    let top = arg(4);
    let frame = store.create(arg(5));
    assert(frame.ok);
    let split = arg(6);
    let pixels = 0;
    let ok = 0;
    let written = 0;
    let last = 0;
    bytes rgba[16];
    let a = stream.read(rgba,0,split);
    let size = a.count;
    encode(frame,rgba,size,width,height,left,top,pixels,last,ok,written);
    if ok {
        let early = stream.write(frame,0,0);
        assert(early.invalid_state && written == 0);
        let b = stream.read(rgba,0,16);
        size = b.count + arg(7);
        last = 1;
        encode(frame,rgba,size,width,height,left,top,pixels,last,ok,written);
    }
    if ok {
        let sent = stream.write(frame,0,written);
        assert(sent.ok && pixels == width * height);
        let done = store.release(frame);
        assert(done.ok);
    } else {
        let probe = stream.write(frame,0,0);
        assert(probe.invalid_state && written == 0);
        let dropped = store.release(frame);
        assert(dropped.invalid_state);
        print(0);
    }
}"#;

fn build() -> tempfile::TempDir {
    build_with_store(CONSUMER, json!(["stdin", "stdout", "store"]))
}

fn build_with_store(source: &str, services: Value) -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(root.join("src/main.gilt"), source).unwrap();
    let manifest = json!({"edition":1,"sources":["src"],
        "verify":{"contracts":"contracts.json","proof":"required"},
        "dependencies":[{"name":"pixelflut","path":"pixelflut"}]});
    fs::write(root.join("gilt.json"), manifest.to_string()).unwrap();
    for file in ["gilt.json", "src/frame.gilt"] {
        let dest = root.join("pixelflut").join(file);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::copy(format!("packages/pixelflut/{file}"), dest).unwrap();
    }
    let result = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(root)
        .args(["runtime", "src/main.gilt", "--out", "build"])
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    let report: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["imports"], json!(["std.v1.store", "std.v1.stream"]));
    assert_eq!(report["required_services"], services);
    let module = &report["dependency_graph"]["packages"]["pixelflut"]["modules"]["frame"];
    assert_eq!(module["interface"]["imports"], json!(["std.v1.store"]));
    assert!(module["interface"]["runtime"]["encode"].is_array());
    temp
}

#[test]
fn require_reviewed_encoder_and_native_runtime() {
    let app = build();
    let root = app.path();
    let traced = Command::new("gcc")
        .current_dir(root)
        .args(["-DGILT_TASK_TRACE=8", "-fsyntax-only", "build/program.c"])
        .output()
        .unwrap();
    assert!(!traced.status.success());
    assert!(
        String::from_utf8_lossy(&traced.stderr)
            .contains("local packages do not support task tracing"),
        "{traced:?}"
    );
    let source = root.join("pixelflut/src/frame.gilt");
    let mut changed = fs::read_to_string(&source).unwrap();
    changed.push('\n');
    fs::write(source, changed).unwrap();
    for (flags, diagnostic) in [
        (&["--verify"][..], "Linux native C runtime"),
        (&["--backend", "direct"], "Linux native C runtime"),
        (
            &["--review", "build/build.json"],
            "review mismatch in dependency_graph",
        ),
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(root)
            .args(["runtime", "src/main.gilt", "--out", "rejected"])
            .args(flags)
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(
            String::from_utf8_lossy(&result.stderr).contains(diagnostic),
            "{result:?}"
        );
        assert!(!root.join("rejected").exists());
    }
}

fn run(app: &tempfile::TempDir, args: [u64; 7], input: &[u8]) -> Vec<u8> {
    let mut child = Command::new(app.path().join("build/program"))
        .args(args.map(|x| x.to_string()))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success(), "{args:?}: {result:?}");
    result.stdout
}

const IMAGE: [u8; 16] = [
    18, 171, 3, 0, 18, 171, 3, 1, 18, 171, 3, 254, 18, 171, 3, 255,
];

#[test]
fn encode_into_a_memory_file() {
    let app = build_with_store(
        &CONSUMER.replace("store.create", "store.memfd"),
        json!(["memfd", "stdin", "stdout", "store"]),
    );
    assert_eq!(
        run(&app, [2, 2, 9, 99, 64, 8, 0], &IMAGE),
        b"PX 10 99 12ab0301\nPX 9 100 12ab03fe\nPX 10 100 12ab03\n"
    );
}

#[test]
fn encode_across_rows_and_blocks() {
    let app = build();
    let expected = b"PX 10 99 12ab0301\nPX 9 100 12ab03fe\nPX 10 100 12ab03\n";
    for split in [4, 8, 12, 16] {
        assert_eq!(
            run(&app, [2, 2, 9, 99, expected.len() as u64, split, 0], &IMAGE),
            expected
        );
    }
    assert_eq!(run(&app, [2, 2, 0, 0, 0, 8, 0], &[0; 16]), b"");
    assert_eq!(
        run(&app, [1, 1, u64::MAX, u64::MAX, 64, 4, 0], &IMAGE[12..]),
        b"PX 18446744073709551615 18446744073709551615 12ab03\n"
    );
}

#[test]
fn discard_failed_frames_even_after_valid_commands() {
    let app = build();
    for (args, input) in [
        ([2, 2, 9, 99, 52, 8, 0], &IMAGE[..]),
        ([2, 2, 9, 99, 4, 8, 0], &IMAGE),
        ([2, 2, 9, 99, 64, 8, 0], &IMAGE[..12]),
        ([2, 2, 9, 99, 64, 8, 0], &IMAGE[..15]),
        ([2, 2, 9, 99, 64, 5, 0], &IMAGE),
        ([3, 1, 9, 99, 64, 8, 0], &IMAGE),
        ([7, 1, 9, 99, 256, 8, 12], &IMAGE),
        ([0, 1, 0, 0, 64, 4, 0], &IMAGE),
        ([1, 0, 0, 0, 64, 4, 0], &IMAGE),
        ([u64::MAX, 2, 0, 0, 64, 4, 0], &IMAGE),
        ([2, 2, u64::MAX, 0, 64, 4, 0], &[0; 16]),
        ([2, 2, 0, u64::MAX, 64, 4, 0], &[0; 16]),
    ] {
        assert_eq!(run(&app, args, input), b"0\n", "{args:?}");
    }
}
