use std::{
    fs,
    process::{Command, Output},
};

#[test]
fn host_review_pins_effects_and_limits_without_claiming_a_proof() {
    let edited = tempfile::tempdir().unwrap();
    let clean = tempfile::tempdir().unwrap();
    let source = "program { import std.v1.file; bytes data[8]; let r=file.read(1,data,4); }";
    let review = edited.path().join("prior/build.json");
    let build = |dir: &tempfile::TempDir, source: &str, flags: &[&str], out: &str| {
        fs::write(dir.path().join("app.gilt"), source).unwrap();
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir.path())
            .args(["runtime", "app.gilt", "--out", out])
            .args(flags)
            .output()
            .unwrap()
    };
    assert!(build(&edited, source, &[], "prior").status.success());
    let flags = ["--review", review.to_str().unwrap()];
    let ok = build(&edited, source, &flags, "accepted");
    assert!(ok.status.success(), "{ok:?}");
    let report: serde_json::Value = serde_json::from_slice(&ok.stdout).unwrap();
    assert_eq!(report["evidence_kind"], "runtime-checks-only");
    assert_eq!(report["io_limits"]["handles"], 2);
    assert_eq!(
        report["review_sha256"],
        gilt::baseline::hash(&fs::read_to_string(&review).unwrap())
    );
    for candidate in [
        source.replace("read", "replace"),
        source.replace(",4", ",8"),
    ] {
        let bad = build(&edited, &candidate, &flags, "new");
        assert_eq!(bad, build(&clean, &candidate, &flags, "new"));
        assert!(!bad.status.success());
        assert!(String::from_utf8_lossy(&bad.stderr).contains("runtime review"));
        assert!(!edited.path().join("new").exists());
    }
    let proof = build(&edited, source, &["--verify", flags[0], flags[1]], "new");
    assert!(String::from_utf8_lossy(&proof.stdout).contains("runtime-proof"));
    let restricted = edited.path().join("restricted.json");
    let mut budget: serde_json::Value =
        serde_json::from_slice(&fs::read(&review).unwrap()).unwrap();
    budget["io_limits"]["pending_bytes"] = 3.into();
    fs::write(&restricted, serde_json::to_vec(&budget).unwrap()).unwrap();
    let flags = ["--review", restricted.to_str().unwrap()];
    let mismatch = build(&edited, source, &flags, "new");
    assert_eq!(mismatch, build(&clean, source, &flags, "new"));
    assert!(!mismatch.status.success());
    assert!(String::from_utf8_lossy(&mismatch.stderr).contains("io_limits"));
    assert!(!edited.path().join("new").exists());
    assert!(!clean.path().join("new").exists());
}

#[test]
fn list_exchange_names_in_assignments_need_no_streams() {
    let body = "import std.v1.clock; let t=clock.wall_ns();
                let read_lists=0; let write_lists=0;
                read_lists=t; write_lists=read_lists; assert(write_lists==t);";
    let compiled = gilt::runtime::compile(&format!("program {{ {body} }}"), false, None).unwrap();
    assert_eq!(compiled.required_services, ["clock"]);
    let tmp = compile(body);
    let result = Command::new(tmp.path().join("out/program"))
        .stdout(fs::File::open(tmp.path().join("app.gilt")).unwrap())
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
}

#[test]
fn legacy_list_input_checks_stdin_before_the_first_statement() {
    let body = "import std.v1.clock; assert(0); let t=clock.wall_ns();
                record Item { n: u8 } budget(1);
                list<Item> a[1] { read_lists(a) {} else {} }";
    let compiled = gilt::runtime::compile(&format!("program {{ {body} }}"), false, None).unwrap();
    assert_eq!(compiled.required_services, ["clock", "stdin"]);
    let tmp = compile(body);
    let result = Command::new(tmp.path().join("out/program"))
        .stdin(fs::File::create(tmp.path().join("write-only")).unwrap())
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(2));
    assert_eq!(result.stderr, b"gilt: read_lists requires readable stdin\n");
}

#[test]
fn mixed_services_include_legacy_io_at_startup() {
    let body = "import std.v1.clock; assert(0); let t=clock.wall_ns(); print(t); lines(1) {}";
    let compiled = gilt::runtime::compile(&format!("program {{ {body} }}"), false, None).unwrap();
    assert_eq!(compiled.required_services, ["clock", "file_read", "stdout"]);
    let tmp = compile(body);
    let result = Command::new(tmp.path().join("out/program"))
        .stdout(fs::File::open(tmp.path().join("app.gilt")).unwrap())
        .output()
        .unwrap();
    assert_eq!(
        result.stderr,
        b"gilt: std.v1.output requires writable stdout\n"
    );
}

#[test]
fn versioned_output_cannot_enter_pure_sources() {
    let tmp = tempfile::tempdir().unwrap();
    let run = |args: &[&str], source| {
        fs::write(tmp.path().join("policy.gilt"), source).unwrap();
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(tmp.path())
            .args(args)
            .output()
            .unwrap()
    };
    for (cmd, source) in [
        ("check", "fn f() -> bool requires output.write(1); { true }"),
        ("prove", "fn f() -> bool ensures output.print(1); { true }"),
        ("test", "test bad { output.print(1) }"),
    ] {
        let result = run(&[cmd, "policy.gilt"], source);
        assert_eq!(result.status.code(), Some(1), "{result:?}");
        assert!(
            String::from_utf8_lossy(&result.stdout).contains("pure expression"),
            "{result:?}"
        );
    }
    let independent = run(
        &["check", "policy.gilt", "--edition", "1"],
        "fn output(import: u8) -> u8 { import }",
    );
    assert!(independent.status.success(), "{independent:?}");
}

#[test]
fn versioned_output_requires_a_program_import() {
    for (body, expected) in [
        ("if 1 { output.print(1); }", "import std.v1.output;"),
        (
            "import std.v2.output; output.print(1);",
            "import std.v1.output;",
        ),
        ("import std.v1.output; output.assert(1);", "output.print"),
        (
            "import std.v1.output; assert(output.print(1));",
            "pure expression",
        ),
    ] {
        let source = format!("program {{ {body} }}");
        let error = gilt::runtime::verify(&source).unwrap_err();
        assert!(error.message.contains(expected), "{error:?}");
    }
}

#[test]
#[ignore = "requires GCC and Z3"]
fn versioned_output_preserves_review_and_legacy_names() {
    let source = "program { import std.v1.output; if 1 { output.write(40+2); } print(7); }";
    let (_, proof) = gilt::runtime::verify_against(source, source).unwrap();
    assert_eq!(proof["imports"], serde_json::json!(["std.v1.output"]));
    let legacy = "program { if 1 { write(40+2); } print(7); }";
    let changed = gilt::runtime::verify_against(legacy, source).unwrap_err();
    assert_eq!(changed.code, "contract-changed");
    assert_eq!(
        run("let output = 42; let import = 7; write(output); print(import);").stdout,
        b"427\n"
    );
}

#[test]
#[cfg(target_os = "linux")]
fn versioned_output_rejects_linux_access_mode_three() {
    use rustix::fs::{Mode, OFlags, open};
    let tmp = compile("import std.v1.output; assert(0); output.print(1);");
    let fd = open("/dev/null", OFlags::from_bits_retain(3), Mode::empty()).unwrap();
    let result = Command::new(tmp.path().join("out/program"))
        .stdout(fd)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(2));
    assert_eq!(
        result.stderr,
        b"gilt: std.v1.output requires writable stdout\n"
    );
}

#[test]
fn versioned_output_checks_reachable_helpers_before_running() {
    let helpers = r#"import std.v1.output;
        fn ready() { output.print("ready"); }
        fn announce() { ready(); }"#;
    let tmp = compile(&format!("{helpers} assert(0); if 0 {{ announce(); }}"));
    let read_only = |tmp: &tempfile::TempDir| {
        Command::new(tmp.path().join("out/program"))
            .stdout(fs::File::open(tmp.path().join("app.gilt")).unwrap())
            .output()
            .unwrap()
    };
    let result = read_only(&tmp);
    assert_eq!(result.status.code(), Some(2));
    assert_eq!(
        result.stderr,
        b"gilt: std.v1.output requires writable stdout\n"
    );
    let unused = compile(helpers);
    assert!(read_only(&unused).status.success());
    assert_eq!(run(&format!("{helpers} announce();")).stdout, b"ready\n");
}

#[test]
fn versioned_output_rechecks_interface_and_backend_before_publication() {
    let edited = tempfile::tempdir().unwrap();
    let clean = tempfile::tempdir().unwrap();
    let source = "program { import std.v1.output; fn send() { output.print(7); } send(); }";
    let build = |dir: &tempfile::TempDir, source: &str, backend, out| {
        fs::write(dir.path().join("app.gilt"), source).unwrap();
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir.path())
            .args(["runtime", "app.gilt", "--backend", backend, "--out", out])
            .output()
            .unwrap()
    };
    let initial = build(&edited, source, "c", "prior");
    assert!(initial.status.success(), "{initial:?}");
    let prior = edited.path().join("prior/program");
    let original = fs::read(&prior).unwrap();
    for (candidate, backend, expected) in [
        (source.to_owned(), "direct", "output.print"),
        (source.replace("v1", "v2"), "c", "std.v1.output"),
        (
            source.replace("import std.v1.output;", ""),
            "c",
            "output.print",
        ),
    ] {
        let result = build(&edited, &candidate, backend, "new");
        let fresh = build(&clean, &candidate, backend, "new");
        assert!(!result.status.success(), "{result:?}");
        assert_eq!(result, fresh);
        assert!(
            String::from_utf8_lossy(&result.stdout).contains(expected),
            "{result:?}"
        );
        assert!(!edited.path().join("new").exists());
        assert_eq!(fs::read(&prior).unwrap(), original);
    }
    let report: serde_json::Value = serde_json::from_slice(&initial.stdout).unwrap();
    assert_eq!(report["required_services"], serde_json::json!(["stdout"]));
    let candidate = source.replace(" send();", "");
    for dir in [&edited, &clean] {
        let result = build(dir, &candidate, "c", "new");
        assert!(result.status.success(), "{result:?}");
        let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(report["imports"], serde_json::json!(["std.v1.output"]));
        assert_eq!(report["required_services"], serde_json::json!([]));
        let run = Command::new(dir.path().join("new/program"))
            .stdout(fs::File::open(dir.path().join("app.gilt")).unwrap())
            .output()
            .unwrap();
        assert!(run.status.success(), "{run:?}");
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn versioned_output_checks_direct_stdout_before_the_first_statement() {
    use rustix::fs::{Mode, OFlags, open};
    let tmp = tempfile::tempdir().unwrap();
    let source =
        "program { import std.v1.output; if arg(1) { output.print(1); output.write(2); } }";
    fs::write(tmp.path().join("app.gilt"), source).unwrap();
    let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(tmp.path())
        .args(["runtime", "app.gilt", "--backend", "direct", "--out", "out"])
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    let program = tmp.path().join("out/program");
    let run = Command::new(&program).arg("1").output().unwrap();
    assert!(run.status.success());
    assert_eq!(run.stdout, b"1\n2");
    for (mode, expected) in [(0, 2), (1, 0), (2, 0), (3, 2)] {
        let fd = open("/dev/null", OFlags::from_bits_retain(mode), Mode::empty()).unwrap();
        let run = Command::new(&program).arg("0").stdout(fd).output().unwrap();
        assert_eq!(run.status.code(), Some(expected), "access mode {mode}");
    }
}

#[test]
#[ignore = "requires GCC and Z3"]
fn versioned_output_protects_helper_effects_and_verifies_the_body() {
    let dir = tempfile::tempdir().unwrap();
    let source = "program { import std.v1.output;
        fn send() { output.print(40+2); }
        fn report() { send(); }
        report();
    }";
    fs::write(dir.path().join("reviewed.gilt"), source).unwrap();
    let build = |source: &str, options: &[&str], out| {
        fs::write(dir.path().join("app.gilt"), source).unwrap();
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir.path())
            .args(["runtime", "app.gilt", "--out", out])
            .args(options)
            .output()
            .unwrap()
    };
    let reviewed = &["--verify", "--baseline", "reviewed.gilt"];
    let faulty = source.replace("40+2", "0-1");
    let error = gilt::runtime::verify(&faulty).unwrap_err();
    assert_eq!(&faulty[error.start..error.end], "0-1");
    let good = build(source, reviewed, "prior");
    assert!(good.status.success(), "{good:?}");
    let report: serde_json::Value = serde_json::from_slice(&good.stdout).unwrap();
    assert_eq!(
        report["source_proof"]["required_services"],
        serde_json::json!(["stdout"])
    );
    let prior = dir.path().join("prior/program");
    let original = fs::read(&prior).unwrap();
    let result = Command::new(&prior)
        .stdout(fs::File::open(dir.path().join("app.gilt")).unwrap())
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(2));
    assert_eq!(
        result.stderr,
        b"gilt: std.v1.output requires writable stdout\n"
    );
    for (candidate, options, expected) in [
        (
            source.replace("print", "write"),
            &reviewed[..],
            "contract-changed",
        ),
        (
            source.replace("40+2", "0-1"),
            &["--verify"][..],
            "runtime-proof",
        ),
        (
            source.to_owned(),
            &["--emit", "module"][..],
            "runtime-target",
        ),
        (
            source.to_owned(),
            &["--emit", "sharedlib"][..],
            "runtime-target",
        ),
    ] {
        let result = build(&candidate, options, "new");
        assert_eq!(result.status.code(), Some(1), "{result:?}");
        let diagnostic = String::from_utf8_lossy(&result.stdout);
        assert!(
            diagnostic.contains(expected) && diagnostic.contains("output."),
            "{result:?}"
        );
        assert!(!dir.path().join("new").exists());
        assert_eq!(fs::read(&prior).unwrap(), original);
    }
}

#[test]
fn versioned_output_runs_and_records_the_service() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(
        tmp.path().join("app.gilt"),
        r#"program { import std.v1.output; output.print("ready"); }"#,
    )
    .unwrap();
    let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(tmp.path())
        .args(["runtime", "app.gilt", "--out", "out"])
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    let report: serde_json::Value = serde_json::from_slice(&build.stdout).unwrap();
    assert_eq!(report["imports"], serde_json::json!(["std.v1.output"]));
    let run = Command::new(tmp.path().join("out/program"))
        .output()
        .unwrap();
    assert!(run.status.success());
    assert_eq!(run.stdout, b"ready\n");
}

fn run(body: &str) -> Output {
    run_input(body, b"before\nmatch\0line\nmatch")
}

fn run_input(body: &str, input: &[u8]) -> Output {
    let tmp = compile(body);
    execute(&tmp, input, "3")
}

fn compile(body: &str) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(dir.join("app.gilt"), format!("program {{ {body} }}")).unwrap();
    let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir)
        .args(["runtime", "app.gilt", "--out", "out"])
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    let report: serde_json::Value = serde_json::from_slice(&build.stdout).unwrap();
    assert_eq!(report["evidence_kind"], "runtime-checks-only");
    assert!(report["source_proof"].is_null());
    assert_eq!(
        report.get("baseline_sha256"),
        Some(&serde_json::Value::Null)
    );
    assert_eq!(report["artifacts"][0]["execution"], "not-run");
    tmp
}

fn execute(tmp: &tempfile::TempDir, input: &[u8], pattern: &str) -> Output {
    let dir = tmp.path();
    fs::write(dir.join("input"), input).unwrap();
    Command::new(dir.join("out/program"))
        .current_dir(dir)
        .args(["input", pattern])
        .output()
        .unwrap()
}

#[test]
#[ignore = "requires GCC and Z3"]
fn emit_checks_each_byte_before_output() {
    let ok = "emit(0); emit(65); emit(255);";
    assert_eq!(run(ok).stdout, b"\0A\xff");
    assert!(gilt::runtime::verify(&format!("program {{ {ok} }}")).is_ok());
    let bad = "emit(65); emit(255+1);";
    let output = run(bad);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(output.stdout, b"A");
    assert!(gilt::runtime::verify(&format!("program {{ {bad} }}")).is_err());
}

#[test]
fn matching_preserves_lines_and_numbers() {
    let fast = compile("matching(1,2) { print(line_number); emit; }");
    let slow = compile("lines(1) { if matches(2) { print(line_number); emit; } }");
    let mut input = b"\nfoo\0foo\n\nbar\n".to_vec();
    input.resize(65535, b'x');
    input.extend_from_slice(b"foo\nbar\nfoo\n\nlast");
    for pattern in [
        "", "^$", "foo", "foo|bar", "x.fo", "xfoo", "[a-z]+", "o.b", "last$", "[^x]+", r"\s",
        "o.*b",
    ] {
        for bytes in [&input[..], b""] {
            let a = execute(&fast, bytes, pattern);
            let b = execute(&slow, bytes, pattern);
            assert!(a.status.success() && b.status.success());
            assert!(a.stdout == b.stdout, "{pattern}");
        }
    }
    assert!(!execute(&fast, b"", "[").status.success());
}

#[test]
fn required_literals_preserve_full_regex_results() {
    let fast = compile("matching(1,2) { print(line_number); emit; }");
    let slow = compile("lines(1) { if matches(2) { print(line_number); emit; } }");
    let mut input =
        b"unrelated\nvalue=9\npre value=2 value=8\npre value=\npre value=5\npre value=8\n"
            .repeat(1500);
    input.extend_from_slice(b"pre\0 value=9");
    for pattern in [
        "pre.*value=[89]",
        "(pre|other).*value=[89]",
        "pre.*value=[89]?",
        "pre.*value=[89]{0,2}",
        "pre.*value=[89]|unrelated",
        "pre.*value=[0-9]",
        "pre.*value=[89].*end=[xy]",
        "(pre.*value=[89])?other",
    ] {
        let a = execute(&fast, &input, pattern);
        let b = execute(&slow, &input, pattern);
        assert!(a.status.success() && b.status.success());
        assert!(a.stdout == b.stdout, "{pattern}");
    }
}

#[cfg(unix)]
#[test]
fn file_walk_ignores_links_and_special_entries() {
    use std::os::unix::{fs::symlink, net::UnixListener};
    let tmp = compile("files(1) { lines() { path; write(\":\"); emit; } }");
    let root = tmp.path().join("tree");
    fs::create_dir_all(root.join("a/b")).unwrap();
    fs::write(root.join("a/b/data"), "deep\n").unwrap();
    fs::write(root.join("top"), "root\n").unwrap();
    symlink("..", root.join("a/cycle")).unwrap();
    symlink("top", root.join("link")).unwrap();
    let _socket = UnixListener::bind(root.join("socket")).unwrap();
    let run = |p: &str| {
        Command::new(tmp.path().join("out/program"))
            .current_dir(tmp.path())
            .arg(p)
            .output()
            .unwrap()
    };
    let out = run("tree/");
    assert!(out.status.success());
    let result = String::from_utf8(out.stdout).unwrap();
    let mut lines: Vec<_> = result.lines().collect();
    lines.sort();
    assert_eq!(lines, ["tree/a/b/data:deep", "tree/top:root"]);
    assert_eq!(run("tree/top").stdout, b"tree/top:root\n");
    assert!(!run("missing").status.success());
}

#[test]
fn parallel_files_keep_each_files_output_together() {
    let tmp = compile(
        r#"let flag = 1; files(1,arg(2)) { let a[1]; matching(3) { a[0]=a[0]+flag; path; write(":"); print(a[0]); } }"#,
    );
    let dir = tmp.path();
    fs::create_dir(dir.join("tree")).unwrap();
    for i in 0..200 {
        fs::write(
            dir.join(format!("tree/f{i}")),
            if i % 3 == 0 {
                "no\n"
            } else {
                "match\nskip\nmatch\n"
            },
        )
        .unwrap();
    }
    let run = |n: &str| {
        Command::new(dir.join("out/program"))
            .current_dir(dir)
            .args(["tree", n, "mat.h"])
            .output()
            .unwrap()
    };
    for n in ["1", "4"] {
        let out = run(n);
        assert!(out.status.success(), "{out:?}");
        let text = String::from_utf8(out.stdout).unwrap();
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 266);
        let mut files = std::collections::BTreeSet::new();
        for pair in lines.as_chunks::<2>().0 {
            let name = pair[0].strip_suffix(":1").unwrap();
            assert_eq!(pair[1], format!("{name}:2"));
            assert!(files.insert(name));
        }
    }
    for n in ["0", "65"] {
        assert!(!run(n).status.success())
    }
    for body in [
        "let x=0; files(1,2){ x=1; }",
        "let x[4]; files(1,2){x[1]=0;}",
        "bytes x[4]; files(1,2){ slice s=x[0,2]{s[0]=1;} }",
    ] {
        let err = gilt::runtime::emit(&format!("program {{ {body} }}")).unwrap_err();
        assert!(err.message.contains("outer variables"));
    }
}

#[test]
fn json_only_skips_legal_whitespace() {
    let tmp = compile("document(1) { json { print(json_kind); } }");
    for b in 0..=32u8 {
        let result = execute(&tmp, &[b'[', b, b'1', b']'], "");
        assert_eq!(
            result.status.success(),
            matches!(b, 9 | 10 | 13 | 32),
            "{b}"
        );
    }
}

#[test]
fn json_numbers_round_like_rust() {
    let tmp = compile("document(1) { json { if json_kind == 5 { print(json_bits); } } }");
    for pos in 2..10 {
        for b in [0, b'/', b':', 0x80, 0xff] {
            let mut input = *b"0.123456789";
            input[pos] = b;
            assert!(!execute(&tmp, &input, "").status.success(), "{input:?}");
        }
    }
    let mut numbers = [
        "-0",
        "1e-323",
        "5e-324",
        "-1e-500",
        "1.7976931348623157e308",
        "9007199254740993",
        "9007199254740995",
        "99999999999999999.9",
        "9007199254740993.0",
        "9007199254740995.0",
        "4503599627370496.5",
        "-4503599627370497.5",
        "9007199254740992.99",
        "9007199254740993.01",
        "0.09007199254740993",
        "9.99999999999999999",
    ]
    .map(String::from)
    .to_vec();
    for scale in 1..=17 {
        let divisor = 10u64.pow(scale);
        for power in 53..=59 {
            for offset in -2..=2 {
                let value = (1u64 << power).checked_add_signed(offset).unwrap();
                numbers.push(format!(
                    "{}.{:0width$}",
                    value / divisor,
                    value % divisor,
                    width = scale as usize
                ));
            }
        }
    }
    let mut seed = 7u64;
    for i in 0..20000 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let digits = (seed % 900000000000000000 + 100000000000000000).to_string();
        let (a, b) = digits.split_at(i % 17 + 1);
        numbers.push(format!("{}{a}.{b}", if seed & 1 == 0 { "" } else { "-" }));
    }
    let result = execute(&tmp, format!("[{}]", numbers.join(",")).as_bytes(), "");
    assert!(result.status.success());
    let text = String::from_utf8(result.stdout).unwrap();
    assert_eq!(text.lines().count(), numbers.len());
    for (n, bits) in numbers.iter().zip(text.lines()) {
        assert_eq!(
            n.parse::<f64>().unwrap().to_bits(),
            bits.parse::<u64>().unwrap(),
            "{n}"
        );
    }
}

#[test]
fn json_validates_before_finishing_and_preserves_tokens() {
    let tmp = compile("document(1) { json { json_emit; } }");
    let ok = execute(
        &tmp,
        br#" { "x" : [ "\uD83D\uDE00", true, null, -0.5 ] } "#,
        "",
    );
    assert!(ok.status.success());
    assert_eq!(ok.stdout, br#"{"x":["\uD83D\uDE00",true,null,-0.5]}"#);
    for bad in [
        b"".as_slice(),
        b"[1,]",
        b"01",
        b"1e309",
        b"null true",
        b"\"\xc0\x80\"",
        br#""\udfff""#,
        br#""\ud800""#,
        b"\"\xf0",
        &[b'['; 256],
    ] {
        assert_eq!(execute(&tmp, bad, "").status.code(), Some(2));
    }
}

#[test]
#[ignore = "requires Z3 and GCC"]
fn owner_writes_after_the_last_slice_read_produce_the_new_bytes() {
    for file in ["app.gilt", "app.proof"] {
        for mode in ["shared ", ""] {
            let source = format!(
                "program {{ bytes b[1]; b[0] = 65;
                    slice {mode}header = b[0,1] {{
                        emit(header[0]);
                        b[0] = 66;
                        emit(b[0]);
                    }}
                }}"
            );
            for verify in [false, true] {
                let tmp = tempfile::tempdir().unwrap();
                fs::write(tmp.path().join(file), &source).unwrap();
                let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
                    .current_dir(tmp.path())
                    .args(["runtime", file])
                    .args(verify.then_some("--verify"))
                    .args(["--out", "out"])
                    .output()
                    .unwrap();
                assert!(build.status.success(), "{build:?}");
                let output = execute(&tmp, b"", "");
                assert!(output.status.success(), "{output:?}");
                assert_eq!(output.stdout, b"AB");
            }
        }
    }
}

#[test]
fn owner_write_conflict_locates_the_borrow_write_and_later_read() {
    for mode in ["shared ", ""] {
        let source = format!(
            "program {{ bytes b[1]; b[0] = 65;
                slice {mode}header = b[0,1] {{
                    b[0] = 66;
                    emit(header[0]);
                }}
            }}"
        );
        let borrow = source.find("slice").unwrap();
        let write = source.find("b[0] = 66").unwrap();
        let read = source.find("header[0]").unwrap();
        for error in [
            gilt::runtime::emit(&source).unwrap_err(),
            gilt::runtime::verify(&source).unwrap_err(),
        ] {
            assert_eq!((error.start, error.end), (write, write + 1));
            assert!(error.message.contains("write to `b`"));
            assert!(
                error
                    .message
                    .contains(&format!("`header` borrowed at byte {borrow}"))
            );
            assert!(
                error
                    .message
                    .contains(&format!("used again at byte {read}"))
            );
        }
    }
}

#[test]
fn selected_slice_captures_only_the_chosen_range_and_releases_both_owners() {
    let tmp = compile(
        "bytes a[2]; bytes b[3]; a[1]=65; b[2]=66;
        let i=arg(1);
        slice shared s=if i { a[1/i,1] } else { b[2/(1-i),1] } {
            i=1-i;
            emit(s[0]);
            a[1]=67; b[2]=68;
            emit(a[1]); emit(b[2]);
        }",
    );
    for (arg, expected) in [("1", b"ACD"), ("0", b"BCD")] {
        let output = Command::new(tmp.path().join("out/program"))
            .arg(arg)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, expected);
    }
}

#[test]
#[cfg(target_os = "linux")]
fn selected_slice_pending_ranges_share_storage_across_readers_and_branches() {
    const READERS: &str = "GILT_TEST_RANGE_READERS";
    if let Ok(readers) = std::env::var(READERS) {
        let readers: usize = readers.parse().unwrap();
        let mut source = String::from("program { bytes a[2]; slice shared s=a[0,1] {");
        for i in 0..readers {
            source += &format!("slice shared r{i}=s[0,1] {{");
        }
        source += &"slice t=a[arg(1),1] {print(t[0]);}".repeat(3000);
        source += &"if arg(2) {".repeat(10);
        source += "print(r0[0]);";
        source += &"}".repeat(readers + 12);
        let code = gilt::runtime::emit(&source).unwrap();
        assert_eq!(code.matches("overlapping slices at byte").count(), 3000);
        let status = fs::read_to_string("/proc/self/status").unwrap();
        println!(
            "{}",
            status.lines().find(|l| l.starts_with("VmHWM:")).unwrap()
        );
        return;
    }
    let peak = |readers| {
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["selected_slice_pending_ranges_share_storage", "--nocapture"])
            .env(READERS, readers)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let stdout = String::from_utf8(output.stdout).unwrap();
        stdout
            .split_once("VmHWM:")
            .unwrap()
            .1
            .split_whitespace()
            .next()
            .unwrap()
            .parse::<usize>()
            .unwrap()
    };
    let one = peak("1");
    let many = peak("24");
    assert!(
        many < one * 2 + 8192,
        "peak KiB: one reader {one}, 24 readers {many}"
    );
}

#[test]
fn selected_slice_follows_shared_ancestors_in_a_deep_chain() {
    let mut body = String::from(
        "bytes a[1]; bytes b[1]; a[0]=65; b[0]=66; let i=arg(2);
         slice shared s0=a[0,1] { slice shared s1=b[0,1] {",
    );
    for n in 2..=45 {
        body.push_str(&format!(
            "slice shared s{n}=if i {{ s{}[0,1] }} else {{ s{}[0,1] }} {{",
            n - 1,
            n - 2
        ));
    }
    body.push_str("emit(s45[0]); a[0]=1; b[0]=1;");
    body.push_str(&"}".repeat(46));
    gilt::runtime::emit(&format!("program {{ {body} }}")).unwrap();
    let output = run(&body);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"B");
}

#[test]
fn direct_rejects_the_nested_owner_in_a_selected_slice() {
    let source = "program { bytes a[1]; bytes b[1]; // café 📦
        slice shared parent=a[0,1] {
            slice shared s=if arg(1) { b[0,1] } else { parent[0,1] } { emit(s[0]); }
        }
    }";
    let at = source.find("parent[").unwrap();
    assert_eq!(
        gilt::runtime::direct_runtime(source).unwrap_err(),
        format!(
            "direct: unsupported nested slice at bytes {at}..{}: parent",
            at + 6
        )
    );
}

#[test]
fn direct_rejects_a_slice_derived_from_a_shared_parent() {
    let source = "program { bytes a[2];
        slice shared parent=a[0,2] {
            slice shared child=parent[1,1] { emit(child[0]); }
        }
    }";
    gilt::runtime::emit(source).unwrap();
    let at = source.find("parent[").unwrap();
    assert_eq!(
        gilt::runtime::direct_runtime(source).unwrap_err(),
        format!(
            "direct: unsupported nested slice at bytes {at}..{}: parent",
            at + 6
        )
    );
}

#[test]
fn direct_accepts_overwritten_computed_slice_inputs() {
    for update in [
        "n=1;",
        "n=arg(2);",
        "while i { n=arg(i); n=1; i=i-1; } n=1;",
        "budget(1); buffer b[1,1] { append(b,1) { n=1; } else { n=2; } } else { return; }",
        "if arg(2) { n=1; } else { n=2; }",
        "if arg(2) { return; } else { n=1; }",
    ] {
        let source = format!(
            "program {{ bytes a[2]; let i=arg(1); let n=arg(i); {update}
                slice s=a[0,n] {{ emit(s[0]); }} }}"
        );
        gilt::runtime::direct_runtime(&source).unwrap();
    }
}

#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn slice_replay_uses_only_the_assigned_inputs_on_each_path() {
    let tmp = tempfile::tempdir().unwrap();
    let source = "program { bytes a[1]; let n=arg(1); let i=arg(2); let m=6;
        while i { n=m; m=arg(3); i=i-1; }
        budget(1); buffer b[1,1] {
            reserve(b,arg(4)) { n=n+1; } else { n=arg(5); }
        } else { return; }
        let copy=0; copy=n; n=arg(4);
        slice s=a[0,copy] { emit(s[0]); }
    }";
    fs::write(tmp.path().join("app.gilt"), source).unwrap();
    for backend in ["direct", "c"] {
        let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(tmp.path())
            .args([
                "runtime",
                "app.gilt",
                "--backend",
                backend,
                "--out",
                backend,
            ])
            .output()
            .unwrap();
        assert!(build.status.success(), "{build:?}");
        for (iterations, extra, expected) in [
            ("0", "0", "count=3 arg(1)=2"),
            ("1", "0", "count=7"),
            ("2", "0", "count=4 arg(3)=3"),
            ("2", "1", "count=5 arg(5)=5"),
        ] {
            let output = Command::new(tmp.path().join(backend).join("program"))
                .args(["2", iterations, "3", extra, "5"])
                .output()
                .unwrap();
            assert_eq!(output.status.code(), Some(2), "{output:?}");
            let error = String::from_utf8_lossy(&output.stderr);
            assert!(error.trim_end().ends_with(expected), "{backend}: {error}");
        }
    }
}

#[test]
fn slice_replay_keeps_each_computed_position_across_iterations() {
    let tmp = compile(
        "bytes a[1]; let i=6; let n=0;
         while i { n=n+arg(i); i=i-1; }
         let copy=n; n=0; slice s=a[0,copy] { print(s[0]); }",
    );
    let output = Command::new(tmp.path().join("out/program"))
        .args(["1", "2", "3", "4", "5", "6"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.ends_with("count=21 arg(1)=1 arg(2)=2 arg(3)=3 arg(4)=4 arg(5)=5 arg(6)=6\n"),
        "{error}"
    );
}

#[test]
fn verified_arguments_report_the_original_expression() {
    for expr in ["arg(i)", "arg(0)", "arg(2147483647)"] {
        let source = format!(
            "program {{ bytes a[1]; let i=arg(1); let n=0;
             n=1+{expr}; let copy=n; slice s=a[0,copy] {{ emit(s[0]); }} }}"
        );
        let error = gilt::runtime::verify(&source).unwrap_err();
        assert_eq!(&source[error.start..error.end], expr, "{error:?}");
    }
}

#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn direct_rejects_computed_slice_inputs_before_publication() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let build = |out| {
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args(["runtime", "app.gilt", "--backend", "direct", "--out", out])
            .output()
            .unwrap()
    };
    let path = dir.join("app.gilt");
    fs::write(&path, "program { print(7); }").unwrap();
    let prior = build("prior");
    assert!(prior.status.success(), "{prior:?}");
    let program = dir.join("prior/program");
    let before = fs::read(&program).unwrap();
    for body in [
        "slice s=a[0,arg(i)] { emit(s[0]); }",
        "let n=arg(i); n=n; slice s=a[0,n] { emit(s[0]); }",
        "let n=1; n=arg(i); slice s=a[0,n] { emit(s[0]); }",
        "let n=1; let m=arg(i); n=1+(m*2); m=1; slice s=a[0,n] { emit(s[0]); }",
        "let n=1; if i { n=2; } else { n=arg(i); } slice s=a[0,n] { emit(s[0]); }",
        "let n=1; budget(1); buffer b[1,1] { append(b,1) { n=2; } else { n=arg(i); } }
            else { return; } slice s=a[0,n] { emit(s[0]); }",
        "let n=1; while i { n=arg(i); i=i-1; } slice s=a[0,n] { emit(s[0]); }",
        "let n=1; let m=1; while i { slice s=a[0,n] { emit(s[0]); }
            n=m; m=arg(i); i=i-1; }",
        "let n=arg(i); let count=n; slice s=a[0,count] { emit(s[0]); }",
        "let n=arg(i); if arg(2) { n=1; } slice s=a[0,n] { emit(s[0]); }",
        "let n=arg(i); if arg(2) { n=1; } else { slice s=a[0,n] { emit(s[0]); } }",
        "let n=arg(i); while i { n=1; i=i-1; } slice s=a[0,n] { emit(s[0]); }",
        "let n=arg(i); budget(1); buffer b[1,1] { n=1; } else {} slice s=a[0,n] { emit(s[0]); }",
        "let n=arg(i); let count=n; n=1; slice s=a[0,count] { emit(s[0]); }",
        "slice s=if arg(i) { a[0,1] } else { a[1,1] } { emit(s[0]); }",
    ] {
        let source = format!("program {{ bytes a[2]; let i=arg(1); // café 📦\n {body} }}");
        let at = source.find("arg(i)").unwrap();
        let message = format!(
            "direct: unsupported computed argument in slice at bytes {at}..{}: arg(i)",
            at + 6
        );
        assert_eq!(gilt::runtime::direct_runtime(&source).unwrap_err(), message);
        fs::write(&path, source).unwrap();
        let failure = build("new");
        assert_eq!(failure.status.code(), Some(2), "{failure:?}");
        assert!(
            String::from_utf8_lossy(&failure.stderr).contains(&message),
            "{failure:?}"
        );
        assert!(!dir.join("new").exists());
        assert!(!build("prior").status.success());
        assert_eq!(fs::read(&program).unwrap(), before);
    }
}

#[test]
fn selected_slice_tracks_the_selector_until_it_changes() {
    let source = "program { bytes a[1]; bytes b[1]; let f=arg(1);
        slice shared h=if f { a[0,1] } else { b[0,1] } {
            if f { b[0]=1; } else { a[0]=1; }
            emit(h[0]);
        }
    }";
    gilt::runtime::emit(source).unwrap();
    for changed in [
        source.replace("b[0]=1", "a[0]=1"),
        source.replace("if f { b", "f=arg(2); if f { b"),
        source.replace("if f { b", "if arg(2) { f=0; } if f { b"),
        source
            .replace("if f { b", "while arg(2) { if f { b")
            .replace("emit(h[0]);", "emit(h[0]); f=0; }"),
    ] {
        let error = gilt::runtime::emit(&changed).unwrap_err();
        assert!(error.message.contains("write to"), "{error:?}");
        assert!(matches!(&changed[error.start..error.end], "a" | "b"));
    }
}

#[test]
fn loop_body_writes_only_the_unselected_owner() {
    let source = "program { bytes a[1]; bytes b[1]; let f=arg(1);
        slice shared h=if f { a[0,1] } else { b[0,1] } {
            while f { b[0]=1; emit(h[0]); return; }
        }
    }";
    for program in [
        source.to_owned(),
        source
            .replace("let f=arg(1);", "")
            .replace(" f {", " arg(1) {"),
    ] {
        gilt::runtime::emit(&program).unwrap();
        let changed = program.replace("b[0]=1", "a[0]=1");
        let error = gilt::runtime::emit(&changed).unwrap_err();
        assert!(error.message.contains("write to"), "{error:?}");
    }
    for changed in [
        source.replace("while f", "f=arg(2); while f"),
        source.replace("while f", "while arg(2)"),
        source.replace(
            "while f { b[0]=1; emit(h[0]); return; }",
            "while f {} b[0]=1; emit(h[0]);",
        ),
    ] {
        assert!(gilt::runtime::emit(&changed).is_err());
    }
}

#[test]
fn repeated_selection_rejects_fixed_overlap_only_for_an_unchanged_selector() {
    let source = "program { bytes a[1]; bytes b[1]; let f=arg(1);
        slice x=if f { a[0,1] } else { b[0,1] } {
            slice y=if f { a[0,1] } else { b[0,1] } { emit(x[0]); }
        }
    }";
    let error = gilt::runtime::emit(source).unwrap_err();
    assert_eq!(error.start, source.rfind("a[0,1]").unwrap());
    assert!(error.message.contains("overlaps active slice `x`"));
    gilt::runtime::emit(&source.replace("slice y", "f=arg(2); slice y")).unwrap();
    gilt::runtime::emit(&source.replace("emit(x[0]);", "")).unwrap();
}

#[test]
fn selected_slice_protects_each_owner_through_reassignment_and_joins() {
    for (initial, change) in [
        ("if i { a[0,1] } else { b[1,1] }", ""),
        ("a[0,1]", "if i { s=b[1,1]; }"),
        ("b[1,1]", "s=if i { a[0,1] } else { b[1,1] };"),
    ] {
        for owner in ["a", "b"] {
            let source = format!(
                "program {{ bytes a[2]; bytes b[2]; let i=arg(1);
                slice shared s={initial} {{ {change}
                    slice shared t=s[0,1] {{ {owner}[0]=1; emit(t[0]); }}
                }}
            }}"
            );
            let error = gilt::runtime::emit(&source).unwrap_err();
            assert!(
                error.message.contains(&format!("write to `{owner}`")),
                "{error:?}"
            );
            assert_eq!(error.start, source.find(&format!("{owner}[0]=1")).unwrap());
            gilt::runtime::emit(&source.replace("emit(t[0]);", "")).unwrap();
        }
    }
}

#[test]
fn parent_reassignment_requires_the_last_reachable_child_use() {
    let body = "bytes a[1]; bytes b[1]; a[0]=65; b[0]=66;
        slice shared p=a[0,1] {
            slice shared h=p[0,1] { emit(h[0]); p=b[0,1]; emit(p[0]); }
        }";
    let output = run(body);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"AB");
    for replacement in [
        "p=b[0,1]; emit(h[0]);",
        "if arg(1) { p=b[0,1]; } emit(h[0]);",
        "while arg(1) { emit(h[0]); p=b[0,1]; }",
        "slice shared child=h[0,1] { p=b[0,1]; emit(child[0]); }",
    ] {
        let source = format!("program {{ {} }}", body.replace("p=b[0,1];", replacement));
        let error = gilt::runtime::emit(&source).unwrap_err();
        assert_eq!(error.start, source.find("p=b").unwrap());
        assert_eq!(&source[error.start..error.end], "p");
        assert!(error.message.contains("reassign `p`"), "{error:?}");
        assert!(error.message.contains("used again at byte"), "{error:?}");
    }
}

#[test]
fn reassigned_slice_cannot_escape_a_local_owner() {
    for range in ["local[0,1]", "if i { a[0,1] } else { local[0,1] }"] {
        let source = format!(
            "program {{ bytes a[2]; let i=arg(1);
            slice shared s=a[0,1] {{
                if i {{ bytes local[1]; s={range}; }}
                emit(s[0]);
            }}
        }}"
        );
        let error = gilt::runtime::emit(&source).unwrap_err();
        assert!(error.message.contains("outlive owner `local`"), "{error:?}");
    }
}

#[test]
fn reassigned_slice_releases_overwritten_and_returning_origins() {
    let output = run("bytes a[1]; bytes b[2]; b[1]=65;
        slice s=a[0,1] {
            if arg(2) { s=b[0,2]; } else { return; }
            a[0]=1;
            slice shared t=s[1,1] { emit(t[0]); }
            s=a[0,1]; b[1]=66;
            s[0]=67; emit(a[0]); emit(b[1]);
        }");
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"ACB");
}

#[test]
fn reassigned_slice_protects_the_next_iteration_and_the_zero_iteration_path() {
    let source = "program { bytes a[1]; bytes b[1]; let i=arg(1);
        slice shared s=a[0,1] {
            while i { b[0]=1; emit(s[0]); s=b[0,1]; i=i-1; }
        }
    }";
    let error = gilt::runtime::emit(source).unwrap_err();
    assert!(error.message.contains("write to `b`"), "{error:?}");
    let after = source
        .replace("b[0]=1; emit(s[0]); ", "")
        .replace("i=i-1; }", "i=i-1; } a[0]=1; emit(s[0]);");
    let error = gilt::runtime::emit(&after).unwrap_err();
    assert!(error.message.contains("write to `a`"), "{error:?}");
    let third = source.replace(
        "b[0]=1; emit(s[0]); s=b[0,1];",
        "if i==3 { s=b[0,1]; } else { emit(s[0]); b[0]=1; }",
    );
    let error = gilt::runtime::emit(&third).unwrap_err();
    assert!(error.message.contains("write to `b`"), "{error:?}");
}

#[test]
#[ignore = "requires GCC and Z3"]
fn verified_packet_split_keeps_checks_for_both_selected_inputs() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(dir.join("app.gilt"), PACKET).unwrap();
    fs::write(dir.join("review.gilt"), PACKET).unwrap();
    let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir)
        .args([
            "runtime",
            "app.gilt",
            "--verify",
            "--baseline",
            "review.gilt",
            "--out",
            "out",
        ])
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    let c = fs::read_to_string(dir.join("out/program.c")).unwrap();
    assert!(c.contains("count>8-start"));
    assert!(c.contains("start<start_header+count_header"));
    assert!(c.contains("checked_index(0ULL, count_tail, \"tail\""));
    for (flag, split, expected) in [("1", "1", b"A"), ("0", "7", b"B")] {
        let output = Command::new(dir.join("out/program"))
            .args([flag, split])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, expected);
    }
    let changed = PACKET.replace("a[0,n]", "b[0,n]");
    let error = gilt::runtime::verify_against(&changed, PACKET).unwrap_err();
    assert_eq!(error.code, "contract-changed");
}

const PACKET: &str = "program {
    bytes a[8]; bytes b[8]; a[0]=65; b[0]=66;
    let flag=arg(1); let n=arg(2);
    if n>0 && n<8 {
        slice header=if flag { a[0,n] } else { b[0,n] } {
            slice tail=if flag { a[n,8-n] } else { b[n,8-n] } {
                tail[0]=header[0];
                emit(tail[0]);
            }
        }
        if flag { assert(a[n]==65); } else { assert(b[n]==66); }
    }
}";

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
#[ignore = "requires GCC and Z3"]
fn packet_splits_match_on_both_native_backends() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    for (case, range, trap) in [
        ("valid", "[n,8-n]", ""),
        ("overlap", "[n-1,8-n]", "overlapping slices"),
        ("outside", "[n,9-n]", "slice outside buffer"),
    ] {
        let source = if trap.is_empty() {
            PACKET.to_owned()
        } else {
            PACKET
                .replace("[n,8-n]", range)
                .replace("a[0,n]", "a[0,n-arg(3)%n]")
                .replace("b[0,n]", "b[0,n-arg(4)%n]")
        };
        fs::write(dir.join("app.gilt"), &source).unwrap();
        fs::write(dir.join("review.gilt"), &source).unwrap();
        let programs = ["c", "direct"].map(|backend| {
            let out = format!("{case}-{backend}");
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_gilt"));
            cmd.current_dir(dir)
                .args(["runtime", "app.gilt", "--backend", backend, "--out", &out]);
            if trap.is_empty() {
                cmd.args(["--verify", "--baseline", "review.gilt"]);
            }
            let build = cmd.output().unwrap();
            assert!(build.status.success(), "{build:?}");
            dir.join(out).join("program")
        });
        for (flag, byte) in [("0", b'B'), ("1", b'A')] {
            for split in 0..=8 {
                let [c, direct] = programs.each_ref().map(|program| {
                    Command::new(program)
                        .args([flag, &split.to_string(), "00", "0"])
                        .output()
                        .unwrap()
                });
                let selected = (1..8).contains(&split);
                let failed = selected && !trap.is_empty();
                assert_eq!(c.status.code(), Some(if failed { 2 } else { 0 }));
                assert_eq!(
                    c.stdout,
                    if selected && !failed {
                        vec![byte]
                    } else {
                        vec![]
                    }
                );
                if failed {
                    assert!(String::from_utf8_lossy(&c.stderr).contains(trap), "{c:?}");
                } else {
                    assert!(c.stderr.is_empty(), "{c:?}");
                }
                assert_eq!(direct, c, "{case} {flag} {split}");
            }
        }
    }
}

#[test]
#[ignore = "requires GCC and Z3"]
fn reviewed_bad_packet_split_replays_on_the_selected_owner() {
    for (owner, replacement, reviewed_tail, goal, trap) in [
        (
            "a",
            "a[n-1,8-n]",
            "if flag { a[n-1,8-n] } else { b[n,8-n] }",
            "disjoint slices",
            "overlapping slices",
        ),
        (
            "b",
            "b[n-1,8-n]",
            "if flag { a[n,8-n] } else { b[n-1,8-n] }",
            "disjoint slices",
            "overlapping slices",
        ),
        (
            "a",
            "a[n,9-n]",
            "if flag { a[n,9-n] } else { b[n,8-n] }",
            "nonempty slice inside buffer",
            "slice outside buffer",
        ),
        (
            "b",
            "b[n,9-n]",
            "if flag { a[n,8-n] } else { b[n,9-n] }",
            "nonempty slice inside buffer",
            "slice outside buffer",
        ),
    ] {
        let review = "program {
            bytes a[8]; bytes b[8]; a[0]=65; b[0]=66;
            let flag=arg(1); let n=arg(2);
            if n>0 && n<8 {
                slice header=if flag { a[0,n] } else { b[0,n] } {
                    slice tail=TAIL {
                        tail[0]=header[0];
                        emit(tail[0]);
                    }
                }
                if flag { assert(a[n]==65); } else { assert(b[n]==66); }
            }
        }"
        .replace("TAIL", reviewed_tail);
        let bad = PACKET.replace(&format!("{owner}[n,8-n]"), replacement);
        let changed = bad.replace("slice tail=if flag", "slice tail=if n");
        assert_eq!(
            gilt::runtime::verify_against(&changed, &review)
                .unwrap_err()
                .code,
            "contract-changed"
        );
        let error = gilt::runtime::verify_against(&bad, &review).unwrap_err();
        assert_eq!(error.code, "runtime-proof");
        assert_eq!(error.start, bad.find(replacement).unwrap());
        assert!(error.message.contains(goal), "{error:?}");
        let argument = |prefix: &str| {
            error
                .message
                .split_whitespace()
                .find_map(|s| s.strip_prefix(prefix))
                .unwrap()
                .parse::<u64>()
                .unwrap()
        };
        let flag = argument("arg(1)=");
        let split = argument("arg(2)=");
        assert_eq!(flag != 0, owner == "a");
        assert!((1..8).contains(&split));
        let tmp = compile(
            bad.strip_prefix("program {")
                .unwrap()
                .strip_suffix('}')
                .unwrap(),
        );
        let output = Command::new(tmp.path().join("out/program"))
            .args([flag.to_string(), split.to_string()])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(trap),
            "{output:?}"
        );
    }
}

#[test]
#[ignore = "requires Z3"]
fn slice_index_proof_marks_the_failing_access_and_limits_replay_to_before_loops() {
    for prefix in [
        "",
        "let i=0; while i<1 invariant i<=1; decreases 1-i; { i=i+1; }",
    ] {
        for statement in ["emit(h[0]+h[arg(1)]);", "h[arg(1)]=h[0];"] {
            let source = format!(
                "// café\nprogram {{ bytes a[1]; {prefix}
                slice h=a[0,1] {{ if arg(1)==2 {{ {statement} }} }} }}"
            );
            let error = gilt::runtime::verify(&source).unwrap_err();
            assert_eq!(error.code, "runtime-proof");
            assert_eq!(&source[error.start..error.end], "h[arg(1)]");
            assert!(error.message.contains("slice index in bounds"), "{error:?}");
            if prefix.is_empty() {
                assert!(error.message.contains("arg(1)=2"), "{error:?}");
            } else {
                assert!(!error.message.contains("replay"), "{error:?}");
                assert!(!error.message.contains("arg(1)="), "{error:?}");
            }
        }
    }
}

#[test]
#[ignore = "requires Z3"]
fn selected_slice_proof_uses_only_the_chosen_range_and_live_ancestors() {
    let source = "program {
        bytes a[2]; bytes b[2]; let f=arg(1);
        slice p=a[0,2] {
            slice x=if f { p[1/f,1] } else { b[f,1] } {
                slice y=if f { b[0,1] } else { a[0,1] } { y[0]=x[0]; }
            }
        }
    }";
    gilt::runtime::verify(source).unwrap();
    let overlap = source.replace("else { a[0,1] }", "else { b[0,1] }");
    let error = gilt::runtime::verify(&overlap).unwrap_err();
    assert!(error.message.contains("disjoint slices"), "{error:?}");
    assert!(error.message.contains("arg(1)=0"), "{error:?}");
}

#[test]
#[ignore = "requires Z3"]
fn loop_writes_through_selected_slices_invalidate_both_buffers() {
    let source = "program {
        bytes a[1]; bytes b[1];
        slice x=if arg(1) { a[0,1] } else { b[0,1] } {
            let i=0;
            while i<1 invariant i<=1; decreases 1-i; { x[0]=1; i=i+1; }
        }
        assert(a[0]==0);
    }";
    for candidate in [source.to_owned(), source.replace("assert(a", "assert(b")] {
        let error = gilt::runtime::verify(&candidate).unwrap_err();
        assert!(
            error.message.contains("cannot prove assertion"),
            "{error:?}"
        );
    }
}

#[test]
fn reviewed_selection_protects_reaching_assignments() {
    let reviewed = "program { bytes a[1]; bytes b[1]; a[0]=65; b[0]=66;
        let first=0; first=1;
        slice shared h=if first { a[0,1] } else { b[0,1] } { emit(h[0]); }
    }";
    for source in [
        reviewed.to_owned(),
        reviewed.replace("first=1;", "let x=0; x=1; first=x;"),
        reviewed.replace("first=1;", "let x=0; x=1; if x { first=2; }"),
        reviewed.replace("first=1;", "bytes x[1]; x[0]=1; first=x[0];"),
    ] {
        let changed = source.replace("=1;", "=0;");
        let error = gilt::runtime::verify_against(&changed, &source).unwrap_err();
        assert_eq!(error.code, "contract-changed");
        assert_eq!(error.start, source.find("=1;").unwrap() + 1);
        assert_eq!(&changed[error.start..error.end], "0");
    }
}

#[test]
fn reviewed_selection_protects_early_exit_and_range_assignments() {
    let reviewed = "program { bytes a[2]; bytes b[2];
        let stop=1; stop=0; if stop { return; }
        let start=0; start=1; let count=0; count=1;
        slice shared h=if arg(1) { a[start,1] } else { b[0,count] } { print(1); }
    }";
    for (before, after) in [
        ("stop=0", "stop=1"),
        ("start=1", "start=0"),
        ("count=1", "count=2"),
    ] {
        let changed = reviewed.replace(before, after);
        let error = gilt::runtime::verify_against(&changed, reviewed).unwrap_err();
        assert_eq!(error.code, "contract-changed");
        assert_eq!(
            error.start,
            reviewed.find(before).unwrap() + before.len() - 1
        );
    }
}

#[test]
#[ignore = "requires Z3"]
fn reviewed_selection_allows_unrelated_and_overwritten_assignments() {
    let reviewed = "program { bytes a[1]; bytes b[1]; a[0]=65;
        let first=0; first=2; first=1;
        slice shared h=if first { a[0,1] } else { b[0,1] } { emit(h[0]); }
    }";
    let changed = reviewed.replace("=65", "=66").replace("=2", "=0");
    gilt::runtime::verify_against(&changed, reviewed).unwrap();
}

#[test]
fn selected_slice_guard_is_protected_by_the_original_review() {
    let reviewed = "program { bytes a[2]; bytes b[2];
        slice s=a[0,1] {
            slice t=if arg(1)==1 { a[arg(1),1] } else { b[0,1] } {
                print(s[0]); print(t[0]);
            }
        }
    }";
    let changed = reviewed.replace("==1", "==0");
    let error = gilt::runtime::verify_against(&changed, reviewed).unwrap_err();
    assert_eq!(error.code, "contract-changed");
    assert_eq!(&changed[error.start..error.end], "0");
}

#[test]
fn selected_slice_overlap_reports_the_buffer_branch_and_numeric_inputs() {
    let body = "bytes a[2]; bytes b[2];
        slice p=if arg(1) { a[0,2] } else { b[0,2] } {
            slice shared s=p[0,1] {
                slice t=p[arg(2),1] { if arg(3) { print(s[0]); } }
            }
        }";
    let tmp = compile(body);
    let source = format!("program {{ {body} }}");
    for (flag, root) in [("0", "b"), ("1", "a")] {
        let output = Command::new(tmp.path().join("out/program"))
            .args([flag, "0", "1", "999"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains(&format!("buffer `{root}`")), "{error}");
        assert!(
            error.contains(&format!(
                "branch at byte {}",
                source.find("if arg(3)").unwrap()
            )),
            "{error}"
        );
        assert!(
            error.contains(&format!("arg(1)={flag} arg(2)=0")),
            "{error}"
        );
        assert!(!error.contains("999"), "{error}");
    }
}

#[test]
fn selected_slice_invalid_derived_range_names_the_original_buffers() {
    let source = "program { bytes a[2]; bytes b[2];
        slice p=if arg(1) { a[0,2] } else { b[0,2] } {
            slice s=p[0,1] { slice t=s[1,1] {} }
        }
    }";
    let error = gilt::runtime::emit(source).unwrap_err();
    assert_eq!(&source[error.start..error.end], "s[1,1]");
    for owner in ["buffer `a`", "buffer `b`"] {
        assert!(error.message.contains(owner), "{error:?}");
    }
}

#[test]
fn selected_slice_replay_accepts_input_and_positions_names() {
    let tmp = compile(
        "bytes a[2]; let input=arg(1); let x=input; let positions_x=x;
         slice s=a[positions_x,1] { print(s[0]); }",
    );
    let output = Command::new(tmp.path().join("out/program"))
        .arg("2")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stderr.ends_with(b"arg(1)=2\n"), "{output:?}");
}

#[cfg(unix)]
#[test]
fn selected_slice_replay_fits_a_small_native_stack() {
    let mut body = String::from("bytes a[1]; let i0=arg(1);");
    for i in 1..=300 {
        body += &format!("let i{i}=i{}+arg(2);", i - 1);
    }
    body += "slice s=a[i300,1] { print(s[0]); }";
    let tmp = compile(&body);
    let output = Command::new("sh")
        .current_dir(tmp.path())
        .args(["-c", "ulimit -s 256 && exec out/program 1 0"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(
        output.stderr.ends_with(b"arg(1)=1 arg(2)=0\n"),
        "{output:?}"
    );
}

#[test]
fn selected_slice_replay_follows_the_chosen_scalar_inputs() {
    let tmp = compile(
        "bytes a[2]; bytes b[2]; let i=arg(1); let flag=arg(2);
         let secret=arg(3); let old=arg(4); old=0;
         slice s=if flag { a[i+old,1] } else { b[secret,1] } {
             slice t=a[arg(5),1] { print(s[0]); }
         }",
    );
    let output = Command::new(tmp.path().join("out/program"))
        .args(["1", "1", "987654", "876543", "1"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.ends_with("arg(1)=1 arg(2)=1 arg(5)=1\n"), "{error}");
    assert!(
        !error.contains("987654") && !error.contains("876543"),
        "{error}"
    );
}

#[test]
fn selected_slice_replay_keeps_the_input_copied_before_reassignment() {
    let tmp = compile(
        "bytes a[1]; let original=arg(1); let copy=original; original=arg(2);
         slice s=a[copy,1] { print(s[0]); }",
    );
    let output = Command::new(tmp.path().join("out/program"))
        .args(["2", "0"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.ends_with("arg(1)=2\n"), "{error}");
    assert!(!error.contains("arg(2)="), "{error}");
}

#[test]
fn selected_slice_replay_omits_unrelated_reads_and_keeps_high_positions() {
    let tmp = compile(
        "bytes a[2]; bytes b[2]; let unrelated=arg(1);
        slice s=b[arg(4),1] {
            s=if arg(64) { a[arg(2),1] } else { b[arg(1),1] };
            slice t=a[arg(arg(3)),1] { print(s[0]); }
        }",
    );
    let mut args = vec!["0"; 65];
    args[0] = "987654";
    args[2] = "65";
    args[63] = "1";
    let output = Command::new(tmp.path().join("out/program"))
        .args(args)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let error = String::from_utf8_lossy(&output.stderr);
    for input in ["arg(2)=0", "arg(3)=65", "arg(64)=1", "arg(65)=0"] {
        assert!(error.contains(input), "{error}");
    }
    assert!(!error.contains("987654"), "{error}");
    assert!(!error.contains("arg(4)="), "{error}");
}

#[test]
fn selected_slice_rejects_overlap_through_either_direct_or_nested_borrow() {
    let source = "program { bytes a[1]; slice s=a[0,1] {
        slice t=if arg(1) { s[0,1] } else { a[0,1] } {
            slice u=a[0,1] { print(t[0]); }
        }
    } }";
    let error = gilt::runtime::emit(source).unwrap_err();
    assert_eq!(error.start, source.find("u=a").unwrap() + 2);
    assert!(error.message.contains("overlaps active slice"), "{error:?}");
    assert!(error.message.contains(&format!(
        "used again at byte {}",
        source.find("t[0]").unwrap()
    )));
}

#[test]
fn selected_slice_overlap_depends_on_the_readers_selected_ancestor() {
    for start in ["arg(2)", "0"] {
        let tmp = compile(&format!(
            "bytes a[2]; bytes b[2]; slice s=a[0,1] {{
                slice t=if arg(1) {{ s[0,1] }} else {{ b[0,1] }} {{
                    slice u=a[{start},1] {{ print(t[0]); }}
                }}
            }}"
        ));
        for flag in ["0", "1"] {
            let output = Command::new(tmp.path().join("out/program"))
                .args([flag, "0"])
                .output()
                .unwrap();
            if flag == "0" {
                assert!(output.status.success(), "{output:?}");
                assert_eq!(output.stdout, b"0\n");
            } else {
                assert_eq!(output.status.code(), Some(2), "{output:?}");
                let error = String::from_utf8_lossy(&output.stderr);
                assert!(error.contains("conflicts with `s`"), "{error}");
                assert!(error.contains("arg(1)=1"), "{error}");
                assert_eq!(error.contains("arg(2)="), start != "0");
            }
        }
    }
}

#[test]
fn selected_slice_overlap_reports_only_the_live_chain() {
    let tmp = compile(
        "bytes a[2]; bytes b[2]; slice shared s=a[0,1] {
            slice shared t=if arg(1) { s[0,1] } else { b[arg(2),1] } {
                slice shared r=if arg(3) { s[0,1] } else { b[0,1] } {
                    slice shared leaf=r[0,1] {
                        slice u=a[0,1] { print(t[0]); print(leaf[0]); }
                    }
                }
            }
        }",
    );
    for (first, second, inputs) in [
        ("0", "0", ""),
        ("1", "0", "arg(1)=1"),
        ("0", "1", "arg(3)=1"),
    ] {
        let output = Command::new(tmp.path().join("out/program"))
            .args([first, "1", second])
            .output()
            .unwrap();
        if inputs.is_empty() {
            assert!(output.status.success(), "{output:?}");
        } else {
            assert_eq!(output.status.code(), Some(2), "{output:?}");
            let error = String::from_utf8_lossy(&output.stderr);
            assert!(error.ends_with(&format!(" {inputs}\n")), "{error}");
            assert_eq!(error.matches(" arg(").count(), 1, "{error}");
        }
    }
}

#[test]
fn selected_slice_overlap_follows_only_derivations_on_the_conflicting_path() {
    let source = "program { bytes a[1]; bytes b[1]; slice s=a[0,1] {
        slice t=s[0,1] {
            if arg(1) { t=b[0,1]; slice u=a[0,1] { print(u[0]); } }
            print(t[0]);
        }
    } }";
    gilt::runtime::emit(source).unwrap();
    let siblings = source
        .replace("slice t=", "slice shared sibling=s[0,1] { slice shared t=")
        .replace("print(t[0]);", "print(t[0]); print(sibling[0]); }");
    let error = gilt::runtime::emit(&siblings).unwrap_err();
    assert_eq!(error.start, siblings.find("u=a").unwrap() + 2);
    assert!(error.message.contains(&format!(
        "used again at byte {}",
        siblings.find("sibling[0]").unwrap()
    )));
}

#[test]
fn selected_slice_reassignment_keeps_each_derivation_separate() {
    let tmp = compile(
        "bytes a[1]; slice s=a[0,1] {
            slice t=s[0,1] {
                if arg(2) { t=if arg(1) { s[0,1] } else { a[0,1] }; }
                print(t[0]);
            }
        }",
    );
    let output = Command::new(tmp.path().join("out/program"))
        .args(["0", "1"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}

#[test]
fn selected_slice_can_replace_a_dead_parent_on_the_direct_arm() {
    let body = "bytes a[1]; a[0]=42; slice s=a[0,1] {
        slice t=if arg(1) { s[0,1] } else { a[0,1] } { print(t[0]); }
    }";
    for (later, expected) in [("", 0), ("print(s[0]);", 2)] {
        let tmp = compile(&body.replace("print(t[0]);", &format!("print(t[0]); {later}")));
        for flag in ["0", "1"] {
            let output = Command::new(tmp.path().join("out/program"))
                .arg(flag)
                .output()
                .unwrap();
            assert_eq!(
                output.status.code(),
                Some(if flag == "0" { expected } else { 0 }),
                "{output:?}"
            );
            if later.is_empty() {
                assert_eq!(output.stdout, b"42\n");
            }
        }
    }
}

#[test]
fn selected_slice_tracks_multiple_origins_when_either_reader_is_reassigned() {
    let source = "program { bytes a[2]; bytes b[1];
        slice shared x=if arg(1) { a[0,1] } else { a[1,1] } {
            slice shared y=if arg(2) { a[0,1] } else { a[1,1] } {
                if arg(3) { x=b[0,1]; } else { y=b[0,1]; }
                slice u=a[0,2] { print(x[0]); print(y[0]); }
            }
        }
    }";
    let error = gilt::runtime::emit(source).unwrap_err();
    assert_eq!(&source[error.start..error.end], "a[0,2]");
    assert!(error.message.contains("overlaps active slice"), "{error:?}");
}

fn check_reader_overlap(
    program: &std::path::Path,
    args: &[&str],
    conflict: Option<&str>,
    readers: usize,
) {
    let output = Command::new(program).args(args).output().unwrap();
    if let Some(view) = conflict {
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(
            error.contains(&format!("conflicts with `{view}`")),
            "{error}"
        );
    } else {
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, b"0\n".repeat(readers));
    }
}

#[test]
fn selected_slice_keeps_the_conflicting_parent_pair_live() {
    let mut body = String::from("bytes a[2];");
    for i in 1..=7 {
        body += &format!("slice shared p{i}=a[1,1] {{ slice shared q{i}=a[1,1] {{");
    }
    for i in 1..7 {
        body += &format!("if arg({i}) {{ p{i}=a[0,1]; q{i}=a[0,1]; }} else {{");
    }
    body += "p7=a[0,1]; q7=a[0,1];";
    body += &"}".repeat(6);
    for i in 1..=7 {
        body += &format!(
            "slice shared r{i}=if arg({}) {{ p{i}[0,1] }} else {{ q{i}[0,1] }} {{",
            i + 6
        );
    }
    body += "slice u=a[0,1] {";
    for i in 1..=7 {
        body += &format!("print(r{i}[0]);");
    }
    body += &"}".repeat(22);
    let source = format!("program {{ {body} }}");
    let error = gilt::runtime::emit(&source).unwrap_err();
    assert_eq!(error.start, source.rfind("a[0,1]").unwrap());
    assert!(error.message.contains("overlaps active slice"), "{error:?}");
    let disjoint = body.replace("=a[0,1];", "=a[1,1];");
    gilt::runtime::emit(&format!("program {{ {disjoint} }}")).unwrap();
    let tmp = compile(&body.replace("q1=a[0,1]", "q1=a[1,1]"));
    let program = tmp.path().join("out/program");
    let mut args = ["0"; 13];
    check_reader_overlap(&program, &args, Some("q7"), 7);
    args[0] = "1";
    check_reader_overlap(&program, &args, None, 7);
    args[6] = "1";
    check_reader_overlap(&program, &args, Some("p1"), 7);
}

#[test]
fn selected_slice_rejects_a_conflict_independent_of_earlier_choices() {
    let mut source = String::from("program { bytes a[2];");
    for i in 1..=12 {
        source += &format!(
            "slice shared r{i}=a[0,1] {{
                if arg({i}) {{ r{i}=a[1,1]; }}
                if arg({}) {{ r{i}=a[1,1]; }}",
            i + 12
        );
    }
    source += "slice shared x=a[1,1] { slice shared y=a[1,1] {
        if arg(25) { x=a[0,1]; } else { y=a[0,1]; }
        slice u=a[0,1] { print(x[0]); print(y[0]);";
    for i in 1..=12 {
        source += &format!("print(r{i}[0]);");
    }
    source += &"}".repeat(16);
    let error = gilt::runtime::emit(&source).unwrap_err();
    assert_eq!(error.start, source.rfind("a[0,1]").unwrap());
}

#[test]
fn selected_slice_rejects_overlap_across_independent_reader_pairs() {
    let mut pairs = String::from("program { bytes a[3];");
    for i in 1..=14 {
        pairs += &format!("slice shared r{i}=a[0,1] {{ if arg({i}) {{ r{i}=a[1,1]; }}");
    }
    for i in (1..=14).step_by(2) {
        let j = i + 1;
        pairs += &format!(
            "if arg({}) {{ r{i}=a[2,1]; }} else {{ r{j}=a[2,1]; }}",
            15 + i
        );
    }
    pairs += "slice u=a[0,2] {";
    for i in 1..=14 {
        pairs += &format!("print(r{i}[0]);");
    }
    pairs += &"}".repeat(16);
    let error = gilt::runtime::emit(&pairs).unwrap_err();
    assert_eq!(&pairs[error.start..error.end], "a[0,2]");
}

#[test]
fn selected_slice_join_agrees_with_the_surviving_byte() {
    for x in 0..3 {
        for y in 0..3 {
            let body = format!(
                "bytes a[3]; bytes b[1];
                slice shared x=a[0,1] {{ slice shared y=a[1,1] {{
                    if arg(1) {{ x=a[{x},1]; }} else {{ y=a[{y},1]; }}
                    if arg(2) {{ x=b[0,1]; }} else {{ y=b[0,1]; }}
                    slice u=a[0,2] {{ print(x[0]); print(y[0]); }}
                }} }}"
            );
            let cases = [("0", "0", 0), ("0", "1", y), ("1", "0", x), ("1", "1", 1)];
            let source = format!("program {{ {body} }}");
            if cases.iter().all(|(_, _, byte)| *byte < 2) {
                let error = gilt::runtime::emit(&source).unwrap_err();
                assert_eq!(&source[error.start..error.end], "a[0,2]");
                assert!(error.message.contains("overlaps active slice"), "{error:?}");
            } else {
                gilt::runtime::emit(&source).unwrap();
            }
            if x == 2 && y == 2 {
                let tmp = compile(&body);
                for (first, second, byte) in cases {
                    let output = Command::new(tmp.path().join("out/program"))
                        .args([first, second])
                        .output()
                        .unwrap();
                    let status = if byte < 2 { 2 } else { 0 };
                    assert_eq!(output.status.code(), Some(status), "{body} {output:?}");
                }
            }
        }
    }
}

#[test]
fn selected_slice_keeps_a_shared_parent_live_through_either_reader() {
    let source = "program { bytes a[1]; bytes b[1];
        slice shared p=a[0,1] {
            slice shared x=b[0,1] { slice shared y=b[0,1] {
                if arg(1) { x=p[0,1]; } else { y=p[0,1]; }
                slice u=a[0,1] { print(x[0]); print(y[0]); }
            } }
        }
    }";
    let error = gilt::runtime::emit(source).unwrap_err();
    assert_eq!(error.start, source.rfind("a[0,1]").unwrap());
    assert!(
        error.message.contains("overlaps active slice `p`"),
        "{error:?}"
    );
    gilt::runtime::emit(&source.replace("y=p", "y=b")).unwrap();
}

#[test]
fn selected_slice_overlap_depends_on_the_byte_each_branch_keeps_live() {
    for first in 0..2 {
        for nested in 0..2 {
            for direct in 0..2 {
                let body = format!(
                    "bytes a[2]; bytes b[1];
                        slice shared p=b[0,1] {{
                        slice shared q=a[{nested},1] {{
                        slice shared r=q[0,1] {{
                        slice shared x=b[0,1] {{ slice shared y=b[0,1] {{
                            if arg(1) {{
                                p=a[{first},1]; x=p[0,1];
                            }} else {{
                                y=if arg(2) {{ r[0,1] }} else {{ a[{direct},1] }};
                            }}
                            slice u=a[0,1] {{ print(x[0]); print(y[0]); }}
                        }} }} }} }} }}"
                );
                let source = format!("program {{ {body} }}");
                let result = gilt::runtime::emit(&source);
                if [first, nested, direct] == [0, 0, 0] {
                    let error = result.unwrap_err();
                    assert_eq!(error.start, source.rfind("a[0,1]").unwrap());
                } else {
                    result.unwrap();
                    let tmp = compile(&body);
                    let program = tmp.path().join("out/program");
                    for (branch, select, byte, view) in [
                        ("1", "0", first, "p"),
                        ("0", "1", nested, "q"),
                        ("0", "0", direct, "y"),
                    ] {
                        check_reader_overlap(
                            &program,
                            &[branch, select],
                            (byte == 0).then_some(view),
                            2,
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn selected_slice_rejects_overlap_when_branches_choose_different_live_readers() {
    let body = "bytes a[1]; bytes b[1];
        slice shared x=b[0,1] { slice shared y=b[0,1] {
            if arg(1) { x=a[0,1]; } else { y=a[0,1]; }
            slice u=a[0,1] { print(x[0]); print(y[0]); }
        } }";
    let source = format!("program {{ {body} }}");
    let error = gilt::runtime::emit(&source).unwrap_err();
    assert_eq!(error.start, source.rfind("a[0,1]").unwrap());
    assert_eq!(&source[error.start..error.end], "a[0,1]");
    assert!(error.message.contains("overlaps active slice"), "{error:?}");

    let swapped = source.replace("=b[", "=a[").replace("=a[0,1];", "=b[0,1];");
    let error = gilt::runtime::emit(&swapped).unwrap_err();
    assert_eq!(error.start, swapped.rfind("a[0,1]").unwrap());

    let joins = "if arg(2) { x=b[0,1]; }".repeat(48);
    let overwritten = source.replace("slice u=", &format!("{joins} slice u="));
    gilt::runtime::emit(&overwritten).unwrap();
    let carried = source.replace("slice u=", "while arg(2) { x=b[0,1]; } slice u=");
    gilt::runtime::emit(&carried).unwrap();

    let tmp = compile(&body.replace("y=a[0,1];", "if arg(2) { y=a[0,1]; }"));
    for (x, y, status) in [("0", "0", 0), ("0", "1", 2), ("1", "0", 2)] {
        let output = Command::new(tmp.path().join("out/program"))
            .args([x, y])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(status), "{output:?}");
        if status == 2 {
            assert!(String::from_utf8_lossy(&output.stderr).contains("overlapping slices"));
        }
    }
}

#[test]
fn selected_slice_rejects_overlap_on_every_loop_exit() {
    let body = "bytes a[2]; slice shared x=a[0,1] { slice shared y=a[1,1] {
        let i=arg(1);
        while i { x=a[1,1]; y=a[0,1]; i=i-1; }
        slice u=a[0,1] { print(x[0]); print(y[0]); }
    } }";
    let source = format!("program {{ {body} }}");
    let error = gilt::runtime::emit(&source).unwrap_err();
    assert_eq!(error.start, source.rfind("a[0,1]").unwrap());
    assert_eq!(&source[error.start..error.end], "a[0,1]");
    assert!(error.message.contains("overlaps active slice"), "{error:?}");

    let unchanged = source.replace("x=a[1,1]; y=a[0,1];", "if arg(2) { x=a[1,1]; y=a[0,1]; }");
    let error = gilt::runtime::emit(&unchanged).unwrap_err();
    assert_eq!(error.start, unchanged.rfind("a[0,1]").unwrap());
    assert!(error.message.contains("overlaps active slice"), "{error:?}");

    let disjoint = source
        .replace("bytes a[2]", "bytes a[3]")
        .replace("slice u=a[0,1]", "slice u=a[2,1]");
    gilt::runtime::emit(&disjoint).unwrap();

    let successive = source.replace(
        "x=a[1,1]; y=a[0,1];",
        "if i==2 { x=a[1,1]; y=a[0,1]; } else { y=a[1,1]; }",
    );
    gilt::runtime::emit(&successive).unwrap();

    let tmp = compile(&body.replace("y=a[0,1];", "y=a[arg(2),1];"));
    for (iterations, byte, conflict) in [
        ("0", "1", Some("x")),
        ("1", "1", None),
        ("2", "0", Some("y")),
    ] {
        let output = Command::new(tmp.path().join("out/program"))
            .args([iterations, byte])
            .output()
            .unwrap();
        if let Some(reader) = conflict {
            assert_eq!(output.status.code(), Some(2), "{output:?}");
            let error = String::from_utf8_lossy(&output.stderr);
            assert!(
                error.contains(&format!("conflicts with `{reader}`")),
                "{error}"
            );
        } else {
            assert!(output.status.success(), "{output:?}");
        }
    }
}

#[test]
fn selected_slice_loop_exits_agree_with_reachable_reader_bytes() {
    let choices = [None, Some(0), Some(1)];
    for x in choices {
        for y in choices {
            for z in choices {
                let mut update = String::new();
                for (reader, byte) in [("x", x), ("y", y), ("z", z)] {
                    if let Some(byte) = byte {
                        update += &format!("{reader}=a[{byte},1];");
                    }
                }
                let mut exits = vec![[0, 1, 1]];
                let mut next = 0;
                while next < exits.len() {
                    let [a, b, c] = exits[next];
                    next += 1;
                    for bytes in [
                        [1, 0, c],
                        [a, 1, 0],
                        [x.unwrap_or(a), y.unwrap_or(b), z.unwrap_or(c)],
                    ] {
                        if !exits.contains(&bytes) {
                            exits.push(bytes);
                        }
                    }
                }
                let access = "slice u=a[0,1] { print(x[0]); print(y[0]); print(z[0]); }";
                for (header, exit) in [(access, ""), ("", access)] {
                    let source = format!(
                        "program {{ bytes a[2];
                        slice shared x=a[0,1] {{ slice shared y=a[1,1] {{ slice shared z=a[1,1] {{
                            let i=arg(1);
                            while i {{
                                {header}
                                if arg(i+1)==1 {{ x=a[1,1]; y=a[0,1]; }}
                                else {{ if arg(i+1)==2 {{ y=a[1,1]; z=a[0,1]; }}
                                       else {{ {update} }} }}
                                i=i-1;
                            }}
                            {exit}
                        }} }} }} }}"
                    );
                    let result = gilt::runtime::emit(&source);
                    if exits.contains(&[1, 1, 1]) {
                        result.unwrap();
                    } else {
                        let error = result.unwrap_err();
                        assert_eq!(error.start, source.find(access).unwrap() + "slice u=".len());
                        assert!(error.message.contains("overlaps active slice"), "{error:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn selected_slice_checks_each_live_range_and_rejects_unavoidable_overlap() {
    let body = "bytes a[4]; bytes b[4];
        slice left=a[0,2] { slice right=b[2,2] {
            slice t=if arg(1) { a[arg(2),1] } else { b[arg(2),1] } {
                emit(left[0]); emit(right[0]); emit(t[0]);
            }
        } }";
    let tmp = compile(body);
    for (flag, view, positions) in [("1", "left", [0, 1]), ("0", "right", [2, 3])] {
        for byte in 0..4 {
            let output = Command::new(tmp.path().join("out/program"))
                .args([flag, &byte.to_string()])
                .output()
                .unwrap();
            if positions.contains(&byte) {
                assert_eq!(output.status.code(), Some(2), "{output:?}");
                let error = String::from_utf8_lossy(&output.stderr);
                assert!(
                    error.contains(&format!("conflicts with `{view}`")),
                    "{error}"
                );
            } else {
                assert!(output.status.success(), "{output:?}");
            }
        }
    }
    let source = format!("program {{ {body} }}")
        .replace("a[arg(2),1]", "a[1,1]")
        .replace("b[arg(2),1]", "b[2,1]");
    let error = gilt::runtime::emit(&source).unwrap_err();
    assert_eq!(&source[error.start..error.end], "a[1,1]");
    assert!(error.message.contains("left"), "{error:?}");
}

#[test]
fn selected_slice_overlap_ends_after_the_last_reachable_use() {
    let body = "bytes a[2]; bytes b[2];
        slice s=if arg(1) { a[0,1] } else { b[0,1] } {
            if arg(2) { print(s[0]); } else {
                slice t=b[arg(1),1] { t[0]=42; print(t[0]); }
            }
        }";
    let tmp = compile(body);
    let output = Command::new(tmp.path().join("out/program"))
        .args(["0", "0"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"42\n");

    let source = "program { bytes a[2]; let i=arg(1);
        slice s=a[0,1] {
            while i { print(s[0]); slice t=a[0,2] { t[0]=1; } i=i-1; }
        }
    }";
    let error = gilt::runtime::emit(source).unwrap_err();
    assert_eq!(&source[error.start..error.end], "a[0,2]");
    assert!(error.message.contains("next loop iteration"), "{error:?}");
    assert!(error.message.contains(&format!(
        "used again at byte {}",
        source.find("s[0]").unwrap()
    )));
    gilt::runtime::emit(&source.replace("i=i-1;", "return;")).unwrap();
}

#[test]
fn selected_slice_rejects_bad_ranges_at_the_chosen_expression() {
    let body = "bytes a[4]; bytes b[4];
        slice s=if arg(1) { a[arg(2),arg(3)] } else { b[1,arg(3)] } { print(s[0]); }";
    let tmp = compile(body);
    let source = format!("program {{ {body} }}");
    for (flag, range) in [("1", "a[arg(2),arg(3)]"), ("0", "b[1,arg(3)]")] {
        let at = source.find(range).unwrap();
        for invalid in ["a[arg(2),0]", "a[18446744073709551615,arg(3)]"] {
            let bad = source.replace(range, invalid);
            let error = gilt::runtime::emit(&bad).unwrap_err();
            assert_eq!(&bad[error.start..error.end], invalid);
        }
        for count in ["0", "18446744073709551615"] {
            let output = Command::new(tmp.path().join("out/program"))
                .args([flag, "1", count])
                .output()
                .unwrap();
            assert_eq!(output.status.code(), Some(2), "{output:?}");
            let error = String::from_utf8_lossy(&output.stderr);
            assert!(
                error.contains(&format!("slice outside buffer at byte {at}")),
                "{error}"
            );
            assert!(error.contains(&format!("start=1 count={count}")), "{error}");
            assert!(error.contains(&format!("arg(3)={count}")), "{error}");
            let literal = format!("{}[1,{count}]", &range[..1]);
            let bad = source.replace(range, &literal);
            let error = gilt::runtime::emit(&bad).unwrap_err();
            assert_eq!(&bad[error.start..error.end], literal);
        }
    }
}

#[test]
fn selected_slice_overlap_agrees_with_owner_byte_sets() {
    for (mode, other_mode, a, b) in [
        ("", "", 2, 2),
        ("shared ", "shared ", 2, 2),
        ("", "shared ", 2, 2),
        ("shared ", "", 2, 2),
        ("", "", 3, 1),
    ] {
        let body = format!(
            "bytes a[5]; bytes b[5];
            slice {mode}s=if arg(1) {{ a[1,2] }} else {{ b[2,2] }} {{
                slice {other_mode}t=if arg(2) {{ a[{a},1] }} else {{ b[{b},1] }} {{
                    slice shared u=s[0,1] {{ print(u[0]); print(t[0]); }}
                }}
            }}"
        );
        let tmp = compile(&body);
        for (flag, owner, bytes) in [("1", "a", [1, 2]), ("0", "b", [2, 3])] {
            for (choice, other, byte) in [("1", "a", a), ("0", "b", b)] {
                let conflict = (mode.is_empty() || other_mode.is_empty())
                    && owner == other
                    && bytes.contains(&byte);
                let output = Command::new(tmp.path().join("out/program"))
                    .args([flag, choice])
                    .output()
                    .unwrap();
                assert_eq!(output.status.code(), Some(if conflict { 2 } else { 0 }));
                if conflict {
                    let source = format!("program {{ {body} }}");
                    let at = source.find(&format!("{other}[{byte},1]")).unwrap();
                    let borrow = source.find(&format!("{owner}[{},2]", bytes[0])).unwrap();
                    let error = String::from_utf8_lossy(&output.stderr);
                    assert!(
                        error.contains(&format!("overlapping slices at byte {at}"))
                            && error.contains(&format!("borrowed at byte {borrow}")),
                        "{error}"
                    );
                }
            }
        }
    }
}

#[test]
fn selected_slice_checks_overlap_only_on_the_selected_buffer() {
    let tmp = compile(
        "bytes a[2]; bytes b[2];
        slice s=if arg(1) { a[0,1] } else { b[0,1] } {
            slice t=b[arg(2),1] { s[0]=65; t[0]=66; emit(s[0]); emit(t[0]); }
        }",
    );
    for (flag, start, exit) in [("0", "0", 2), ("0", "1", 0), ("1", "0", 0)] {
        let output = Command::new(tmp.path().join("out/program"))
            .args([flag, start])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(exit), "{output:?}");
        if exit == 0 {
            assert_eq!(output.stdout, b"AB");
        } else {
            assert!(String::from_utf8_lossy(&output.stderr).contains("overlapping slices"));
        }
    }
}

#[test]
fn selected_slice_blocks_moves_and_growth_of_either_buffer_until_last_use() {
    for change in [
        "let c=move(a);",
        "reserve(b,1) {} else {}",
        "truncate(a,0);",
        "append(b,1) {} else {}",
    ] {
        let source = format!(
            "program {{ budget(8);
            buffer a[1,2] {{ buffer b[1,2] {{
                slice shared s=if arg(1) {{ a[0,1] }} else {{ b[0,1] }} {{
                    {change} emit(s[0]);
                }}
            }} else {{}} }} else {{}}
        }}"
        );
        let error = gilt::runtime::emit(&source).unwrap_err();
        assert!(error.message.contains("shared slice `s`"), "{error:?}");
        gilt::runtime::emit(&source.replace("emit(s[0]);", "")).unwrap();
    }
}

#[test]
fn slice_reuse_follows_each_branch_and_its_continuation() {
    for body in [
        "if i { b[0]=1; } else { emit(s[0]); }",
        "if i { emit(s[0]); } else { b[0]=1; }",
        "while i { b[0]=1; i=0; }",
    ] {
        let source = format!("program {{ bytes b[1]; let i=arg(1); slice s=b[0,1] {{ {body} }} }}");
        gilt::runtime::emit(&source).unwrap();
    }
    assert_exclusive_conflict("if i { b[0]=1; } emit(s[0]);");
    assert_exclusive_conflict("if i { emit(s[0]); } else { b[0]=1; } emit(s[0]);");
    for body in [
        "if i { b[0]=1; } emit(s[0]);",
        "b[0]=1; if i { emit(s[0]); }",
    ] {
        let source = format!("program {{ bytes b[1]; let i=arg(1); slice s=b[0,1] {{ {body} }} }}");
        let error = gilt::runtime::emit(&source).unwrap_err();
        assert!(
            error
                .message
                .contains(&format!("branch at byte {}", source.find("if").unwrap()))
        );
    }
}

#[test]
fn slice_reads_on_a_loop_back_edge_prevent_owner_reuse() {
    for body in [
        "while i { emit(s[0]); b[0]=1; }",
        "while i { if i { b[0]=1; } else { emit(s[0]); } }",
        "while s[0] { b[0]=1; }",
        "lines(0) { emit(s[0]); b[0]=1; }",
    ] {
        let source =
            format!("program {{ bytes b[1]; let i=arg(1); slice shared s=b[0,1] {{ {body} }} }}");
        for error in [
            gilt::runtime::emit(&source).unwrap_err(),
            gilt::runtime::verify(&source).unwrap_err(),
        ] {
            assert_eq!(error.start, source.find("b[0]=").unwrap());
            assert!(error.message.contains("next loop iteration"));
            assert!(error.message.contains(&format!(
                "used again at byte {}",
                source.find("s[0]").unwrap()
            )));
        }
    }
}

#[test]
fn return_only_exits_a_sequential_file_walk() {
    let prefix = "files(1,2) { print(1); }";
    let sequential = format!("program {{ {prefix} files(1) {{ return; }} }}");
    gilt::runtime::emit(&sequential).unwrap();
    let parallel = "program { files(1,2) { return; } }";
    assert!(gilt::runtime::emit(parallel).is_err());
}

#[test]
#[ignore = "requires Z3 and GCC"]
fn slice_reuse_on_return_does_not_reach_a_loop_or_join() {
    let source = "program { bytes b[1]; b[0]=65; let i=arg(1);
        slice shared s=b[0,1] {
            while i invariant i <= 18446744073709551615; decreases i; {
                emit(s[0]);
                if i == 1 { b[0]=66; emit(b[0]); return; }
                i=i-1;
            }
            assert(i == 0);
            emit(s[0]);
        }
    }";
    for verify in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("app.gilt"), source).unwrap();
        let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(tmp.path())
            .args(["runtime", "app.gilt"])
            .args(verify.then_some("--verify"))
            .args(["--out", "out"])
            .output()
            .unwrap();
        assert!(build.status.success(), "{build:?}");
        for (arg, expected) in [("0", "A"), ("2", "AAB")] {
            let output = Command::new(tmp.path().join("out/program"))
                .arg(arg)
                .output()
                .unwrap();
            assert!(output.status.success());
            assert_eq!(output.stdout, expected.as_bytes());
        }
    }
    assert!(gilt::runtime::emit(&source.replace("return;", "")).is_err());
}

#[test]
#[ignore = "requires Z3 and GCC"]
fn derived_slice_reads_keep_the_owner_borrowed() {
    let body = "bytes b[5]; b[3]=65; slice s=b[1,3] {
        slice shared t=s[1,2] {
            slice shared u=t[1,1] { emit(u[0]); b[3]=66; emit(b[3]); }
        }
    }";
    let source = format!("program {{ {body} }}");
    gilt::runtime::verify(&source).unwrap();
    assert_eq!(run(body).stdout, b"AB");
    for write in ["b[3]=66;", "s[2]=66;"] {
        let bad = source.replace("emit(u[0]); b[3]=66;", &format!("{write} emit(u[0]);"));
        for error in [
            gilt::runtime::emit(&bad).unwrap_err(),
            gilt::runtime::verify(&bad).unwrap_err(),
        ] {
            assert_eq!(error.start, bad.find(write).unwrap());
            assert!(
                error
                    .message
                    .contains(&format!("used again at byte {}", bad.find("u[0]").unwrap()))
            );
        }
    }
    assert!(gilt::runtime::emit(&source.replace("t[1,1]", "t[2,1]")).is_err());
    assert!(gilt::runtime::emit(&source.replace("shared u", "u")).is_err());
    let dynamic = body.replace("s[1,2]", "s[1,arg(2)]");
    let tmp = compile(&dynamic);
    assert_eq!(execute(&tmp, b"", "2").stdout, b"AB");
    let outside = execute(&tmp, b"", "1");
    assert_eq!(outside.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&outside.stderr).contains("slice outside buffer"));
    let invalid = format!("program {{ {dynamic} }}");
    assert!(gilt::runtime::verify(&invalid).is_err());
    let guarded = format!("program {{ if arg(2) == 2 {{ {dynamic} }} }}");
    gilt::runtime::verify(&guarded).unwrap();
}

#[test]
fn exclusive_slice_access_follows_index_and_value_evaluation() {
    for body in ["s[0] = b[0];", "s[b[0]] = 0;", "emit(s[b[0]]);"] {
        assert_exclusive_conflict(body);
    }
}

fn assert_exclusive_conflict(body: &str) {
    let source = format!("program {{ bytes b[1]; let i=0; slice s=b[0,1] {{ {body} }} }}");
    for result in [
        gilt::runtime::emit(&source).map(|_| ()),
        gilt::runtime::verify(&source).map(|_| ()),
    ] {
        let error = result.expect_err(body);
        assert_eq!(error.start, source.find("b[0]").unwrap(), "{body}");
        assert!(error.message.contains("exclusive slice `s`"), "{body}");
    }
}

#[test]
fn exclusive_slice_in_a_loop_header_is_used_again() {
    for body in [
        "while s[0] == b[0] && i < 2 invariant i <= 2; decreases 2-i; { i=i+1; }",
        "while b[0] == s[0] && i < 2 invariant i <= 2; decreases 2-i; { i=i+1; }",
        "while s[0] == i invariant b[0] == 0; { i=i+1; }",
        "while s[0] == i decreases b[0]; { i=i+1; }",
    ] {
        assert_exclusive_conflict(body);
    }
}

#[test]
fn owner_access_can_follow_a_final_slice_read_in_an_index_or_value() {
    for body in ["emit(b[s[0]]);", "b[0] = s[0];", "b[s[0]] = 42;"] {
        let source = format!("program {{ bytes b[1]; slice s=b[0,1] {{ {body} emit(b[0]); }} }}");
        gilt::runtime::emit(&source).unwrap();
        gilt::runtime::verify(&source).unwrap();
    }
}

#[test]
fn disjoint_slices_agree_with_byte_sets() {
    let ranges: Vec<_> = (0..8)
        .flat_map(|i| (1..=8 - i).map(move |n| (i, n)))
        .collect();
    for &(i, n) in &ranges {
        for &(j, m) in &ranges {
            let overlap = (i..i + n).any(|byte| (j..j + m).contains(&byte));
            for (a, c) in [
                ("", ""),
                ("shared ", ""),
                ("", "shared "),
                ("shared ", "shared "),
            ] {
                let source = format!(
                    "program {{ bytes b[8]; slice {a}a = b[{i},{n}] {{ slice {c}c = b[{j},{m}] {{ print(a[0]); print(c[0]); }} }} }}"
                );
                let permitted = !overlap || (!a.is_empty() && !c.is_empty());
                assert_eq!(gilt::runtime::emit(&source).is_ok(), permitted, "{source}");
            }
        }
    }
}

#[test]
#[ignore = "requires Z3 and GCC"]
fn shared_views_allow_overlapping_reads_and_restore_writes() {
    let body = "bytes b[8]; b[3] = 42; slice shared a = b[1,4] {
        slice shared c = b[3,3] {
            assert(a[2] == c[0]); assert(b[3] == 42);
            slice tail = b[6,2] { tail[0] = c[0]; }
        }
        print(a[2]);
    }
    slice shared = b[0,4] { shared[3] = 7; }
    print(b[3]); print(b[6]);";
    let source = format!("program {{ {body} }}");
    gilt::runtime::verify(&source).unwrap();
    assert_eq!(run(body).stdout, b"42\n7\n42\n");
    for write in ["a[0] = 2;", "c[0] = 2;", "b[7] = 2;"] {
        let bad = source.replace("assert(b[3] == 42);", write);
        assert!(
            gilt::runtime::emit(&bad)
                .unwrap_err()
                .message
                .contains("shared slice")
        );
        assert!(gilt::runtime::verify(&bad).is_err());
    }
    let past = body.replace("print(a[2]);", "print(a[4]);");
    assert!(gilt::runtime::verify(&format!("program {{ {past} }}")).is_err());
    assert!(!run(&past).status.success());
    assert!(gilt::runtime::emit(&source.replace("print(b[6]);", "print(c[0]);")).is_err());
}

#[test]
#[ignore = "requires Z3"]
fn disjoint_writes_preserve_the_other_slice() {
    let body = "bytes b[8]; slice a = b[0,4] { slice c = b[4,4] {
        let i = arg(2) % 4;
        a[i] = 10; c[i] = 20;
        assert(a[i] == 10);
    } } print(b[3]); print(b[7]);";
    let source = format!("program {{ {body} }}");
    gilt::runtime::verify(&source).unwrap();
    assert!(gilt::runtime::verify(&source.replace("== 10", "== 20")).is_err());
    assert_eq!(run(body).stdout, b"10\n20\n");
}

#[test]
#[ignore = "requires Z3 and GCC"]
fn dynamic_slices_capture_bounds_and_check_aliases_on_entry() {
    let source = include_str!("../examples/split_buffer.gilt");
    gilt::runtime::verify(source).unwrap();
    for (old, new) in [
        ("buf[split,", "buf[split - 1,"),
        ("split < 8", "split <= 8"),
        ("right[0]", "right[8 - split]"),
    ] {
        assert!(gilt::runtime::verify(&source.replace(old, new)).is_err());
    }
    let body = "bytes b[8]; let i=arg(2)%4; let n=2;
        slice a=b[i,n] { i=0; n=1; a[1]=7;
            slice c=b[5,3] { c[0]=a[1]; }
        }
        assert(b[5]==7); print(b[4]);";
    gilt::runtime::verify(&format!("program {{ {body} }}")).unwrap();
    assert_eq!(run(body).stdout, b"7\n");
    let overlap = body.replace("5,3", "4,3").replace("assert(b[5]==7);", "");
    assert!(
        gilt::runtime::verify(&format!("program {{ {overlap} }}"))
            .unwrap_err()
            .message
            .contains("disjoint")
    );
    assert!(!run(&overlap).status.success());
    let shared = "bytes b[8]; let i=arg(2)%4; slice shared a=b[i,2] {
        slice shared c=b[i+1,2] { assert(a[1]==c[0]); }
    }";
    gilt::runtime::verify(&format!("program {{ {shared} }}")).unwrap();
    assert!(run(shared).status.success());
    let tmp = compile(
        "bytes b[8]; slice a=b[arg(1),arg(2)] {
            slice c=b[arg(3),arg(4)] { assert(a[0]==c[0]); print(1); }
        }",
    );
    let ranges = [
        (0, 1),
        (0, 4),
        (1, 3),
        (4, 4),
        (7, 1),
        (8, 1),
        (0, 0),
        (7, 2),
        (u64::MAX, 2),
        (1, u64::MAX),
    ];
    for (a, n) in ranges {
        for (c, m) in ranges {
            let valid = |i: u64, len: u64| len > 0 && i < 8 && len <= 8 - i;
            let allowed =
                valid(a, n) && valid(c, m) && (a..a + n).all(|i| !(c..c + m).contains(&i));
            let output = Command::new(tmp.path().join("out/program"))
                .args([a, n, c, m].map(|v| v.to_string()))
                .output()
                .unwrap();
            assert_eq!(output.status.success(), allowed, "{a},{n} and {c},{m}");
            assert_eq!(output.stdout == b"1\n", allowed);
        }
    }
}

#[test]
fn exclusive_byte_views_share_storage_and_enforce_both_bounds() {
    let src = include_str!("../examples/bytes.gilt");
    gilt::runtime::verify(src).unwrap();
    for (old, new) in [("payload[255]", "payload[256]"), ("arg(1) % 256", "arg(1)")] {
        assert!(gilt::runtime::verify(&src.replace(old, new)).is_err());
    }
    for (old, new) in [
        ("payload[0] = value", "storage[0] = value"),
        ("2,256", "5,256"),
        ("2,256", "18446744073709551615,1"),
        ("print(storage[257])", "print(payload[0])"),
    ] {
        assert!(gilt::runtime::emit(&src.replace(old, new)).is_err());
    }
    let body = "bytes buf[4]; slice part = buf[1,2] { part[1] = 255; } print(buf[2]);";
    assert_eq!(run(body).stdout, b"255\n");
    assert!(!run(&body.replace("255", "256")).status.success());
    assert!(!run(&body.replace("part[1]", "part[2]")).status.success());
}

#[test]
fn lines_cross_buffers_and_restart_at_the_next_file() {
    let mut input = b"\nfirst\n".to_vec();
    input.resize(65534, b'x');
    input.extend_from_slice(b"needle\0");
    input.resize(196607, b'y');
    input.extend_from_slice(b"\nlast");
    let out = run_input(
        r#"
        lines(1) { emit; }
        lines(1) { if find(0,"needle") < length { print(find(0,"needle")); } }
    "#,
        &input,
    );
    assert!(out.status.success());
    input.extend_from_slice(b"65527\n");
    assert_eq!(out.stdout, input);
}

#[test]
fn dense_literal_candidates_preserve_the_first_complete_match() {
    let mut body = String::new();
    let mut needles = Vec::new();
    for n in [2, 3, 31, 32, 33, 64, 255, 256, 257] {
        let mut needle = "a".repeat(n);
        needle.replace_range(n / 2..n / 2 + 1, "b");
        body.push_str(&format!("print(find(1,\"{needle}\"));"));
        needles.push(needle);
    }
    let mut input = String::new();
    let mut expected = String::new();
    for offset in [1, 2, 33, 127, 254, 255, 256, 257, 288, 513, 65535] {
        for needle in &needles {
            let line = format!("{}{needle}", "a".repeat(offset));
            for candidate in &needles {
                let first = line[1..].find(candidate).map_or(line.len(), |i| i + 1);
                expected.push_str(&format!("{first}\n"));
            }
            input.push_str(&line);
            input.push('\n');
        }
    }
    let out = run_input(&format!("lines(1) {{ {body} }}"), input.as_bytes());
    assert!(out.status.success());
    assert_eq!(String::from_utf8(out.stdout).unwrap(), expected);
}

#[test]
fn literal_search_checks_candidates_and_vector_tails() {
    let mut input = String::new();
    let mut expected = String::new();
    for offset in 0..321 {
        let line = format!("abc{}axcabcabc", "x".repeat(offset));
        input.push_str(&format!("{line}\n"));
        expected.push_str(&format!("{}\n{}\n", offset + 6, line.len()));
    }
    let out = run_input(
        r#"lines(1) { print(find(1,"abc")); print(find(1,"azc")); }"#,
        input.as_bytes(),
    );
    assert!(out.status.success());
    assert_eq!(out.stdout, expected.as_bytes());
}

#[test]
fn arrays_and_lines() {
    let out = run(r#"
        let a[3]; let i = 0;
        while i < arg(2) { a[i] = i * 2; i = i + 1; }
        assert(a[2] == 4 && arg_is(1, "input"));
        print(a[0] + a[1] + a[2]);
        lines(1) { if find(0,"match") < length && byte(0) == 109 { emit; } }
    "#);
    assert!(out.status.success());
    assert_eq!(out.stdout, b"6\nmatch\0line\nmatch");
}

#[test]
fn traps() {
    for (body, msg) in [
        ("let a[2]; a[2] = 1;", "index"),
        ("print(0-1);", "underflow"),
        ("print(18446744073709551615+1);", "overflow"),
        ("print(1/0);", "division"),
        ("lines(1) { print(byte(length)); }", "index"),
    ] {
        let out = run(body);
        assert_eq!(out.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&out.stderr).contains(msg));
    }
}

#[test]
fn dialect_boundary() {
    assert!(gilt::syntax::parse("program { print(1); }").is_err());
    for source in [
        "fn f() -> u8 { 1 }",
        "program { emit; }",
        "program { let a[0]; }",
        "program { if 1 { let x = 1; } print(x); }",
        "program { print(1); } extra",
        "program { let x = x; }",
        "program { let x = 1; x[0] = 2; }",
    ] {
        assert!(gilt::runtime::emit(source).is_err(), "{source}");
    }
}

const FILL: &str = include_str!("../examples/array_fill.gilt");

#[test]
#[ignore = "requires Z3 and GCC"]
fn reviewed_runtime_contracts_survive_body_repairs() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(dir.join("reviewed.gilt"), FILL).unwrap();
    let run = |source: &str, out: &str| {
        fs::write(dir.join("candidate.gilt"), source).unwrap();
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args([
                "runtime",
                "candidate.gilt",
                "--verify",
                "--baseline",
                "reviewed.gilt",
                "--out",
                out,
            ])
            .output()
            .unwrap()
    };
    let edit = |rhs: &str| FILL.replace("values[i] = i + 1;", &format!("values[i] = {rhs};"));
    let repaired = run(&edit("1 + i"), "accepted");
    assert!(repaired.status.success(), "{repaired:?}");
    let report: serde_json::Value = serde_json::from_slice(&repaired.stdout).unwrap();
    assert_eq!(report["source_sha256"], gilt::baseline::hash(edit("1 + i")));
    assert_eq!(report["baseline_sha256"], gilt::baseline::hash(FILL));
    let artifact = &report["artifacts"][0];
    assert_eq!(
        artifact["sha256"],
        gilt::baseline::hash(fs::read(dir.join("accepted/program")).unwrap())
    );
    assert_eq!(artifact["backend"], "c");
    let machine = Command::new("gcc").arg("-dumpmachine").output().unwrap();
    assert_eq!(
        artifact["abi"],
        String::from_utf8_lossy(&machine.stdout).trim()
    );
    assert_eq!(artifact["execution"], "not-run");
    assert_eq!(artifact["translation_validation"], "not-run");
    assert_eq!(
        report["source_proof"]["baseline_sha256"],
        gilt::baseline::hash(FILL)
    );
    let output = Command::new(dir.join("accepted/program"))
        .args(["3", "2"])
        .output()
        .unwrap();
    assert_eq!(output.stdout, b"3\n");
    for bad in [
        FILL.replace("assert(i == count);", ""),
        FILL.replace("assert(i == count);", "if 0 { assert(i == count); }"),
        FILL.replace("invariant i <= count;", "invariant 1;"),
        FILL.replace("decreases count - i;", "decreases 1;"),
        FILL.replace("if probe < count", "if 0"),
        FILL.replace("print(values[probe]);", "print(0);"),
        FILL.replace("arg(2)", "arg(1)"),
        edit("arg(3)"),
        edit("0").replace("probe + 1", "0"),
    ] {
        let result = run(&bad, "rejected");
        assert_eq!(result.status.code(), Some(1), "{result:?}");
        assert!(
            String::from_utf8_lossy(&result.stdout).contains("runtime baseline"),
            "{result:?}"
        );
        assert!(!dir.join("rejected").exists());
    }
    let faulty = run(&edit("0"), "faulty");
    assert_eq!(faulty.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&faulty.stdout).contains("cannot prove"));
    assert!(!dir.join("faulty").exists());
}

#[test]
fn rejects_unsupported_proofs_before_invoking_solver() {
    for body in [
        "while 1 {}",
        "while 1 invariant 1; {}",
        "while 1 decreases 1; {}",
        "lines(1) { emit; }",
        "let i = 1; print(arg(i));",
        "assert(arg_is(1,\"x\"));",
        "let i = 0; while i invariant forall i < 2: 1; decreases i; {}",
        "print(1);",
    ] {
        assert!(
            gilt::runtime::verify(&format!("program {{ {body} }}")).is_err(),
            "{body}"
        );
    }
}

#[test]
fn runtime_never_consumes_verify_as_a_path() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(tmp.path().join("bad.gilt"), "program { assert(0); }").unwrap();
    for flag in ["--out", "--baseline"] {
        for value in [Some("--verify"), Some(""), Some("-x"), None] {
            let result = Command::new(env!("CARGO_BIN_EXE_gilt"))
                .current_dir(tmp.path())
                .args(["runtime", "bad.gilt", flag])
                .args(value)
                .output()
                .unwrap();
            assert!(!result.status.success(), "{result:?}");
            assert!(
                String::from_utf8_lossy(&result.stderr)
                    .contains(&format!("expected a value for {flag}"))
            );
            assert_eq!(tmp.path().read_dir().unwrap().count(), 1);
        }
    }
}

#[test]
#[ignore = "requires Z3"]
fn verified_build_preserves_runtime_checks_and_blocks_bad_output() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let compile = |src: &str, out: &str| {
        fs::write(dir.join("app.gilt"), src).unwrap();
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args(["runtime", "app.gilt", "--verify", "--out", out])
            .output()
            .unwrap()
    };
    let build = compile(FILL, "verified");
    assert!(build.status.success(), "{build:?}");
    let report: serde_json::Value = serde_json::from_slice(&build.stdout).unwrap();
    assert_eq!(report["source_proof"]["loops"], 1);
    assert_eq!(
        report["source_proof"]["u64_arguments"],
        serde_json::json!([1, 2])
    );
    assert_eq!(report["executables_validated"], false);
    assert_eq!(
        fs::read_to_string(dir.join("verified/program.c")).unwrap(),
        gilt::runtime::emit(FILL).unwrap()
    );
    for (count, probe, expected) in [
        (0, 0, 0),
        (1, 0, 1),
        (255, 255, 0),
        (256, 255, 256),
        (257, 255, 0),
    ] {
        let out = Command::new(dir.join("verified/program"))
            .args([count.to_string(), probe.to_string()])
            .output()
            .unwrap();
        assert!(out.status.success());
        assert_eq!(out.stdout, format!("{expected}\n").as_bytes());
    }
    let bad = compile(
        &FILL.replace("values[i] = i + 1", "values[i] = i"),
        "broken",
    );
    assert!(!bad.status.success());
    assert!(!dir.join("broken").exists());
    assert!(String::from_utf8_lossy(&bad.stdout).contains("invariant after an iteration"));
}

#[test]
#[ignore = "requires Z3"]
fn inductive_failures() {
    for (body, label) in [
        (
            "let i=0; while i<4 invariant i>0; decreases 4-i; {i=i+1;}",
            "on entry",
        ),
        (
            "let i=0; while i<4 invariant i<=4; decreases 4-i; {i=i;}",
            "strict decrease",
        ),
        (
            "let i=0; while i<4 invariant i<=4; decreases 4-i; {if arg(1) {i=i+1;}}",
            "strict decrease",
        ),
        (
            "let a[4]; let i=0; while i<=4 invariant i<=5; decreases 5-i; {a[i]=1; i=i+1;}",
            "bounds",
        ),
        ("let a[4]; print(a[arg(1)]);", "bounds"),
        ("let i=arg(1); print(i+1);", "u64 range"),
        ("let i=arg(1); print(1/i);", "nonzero divisor"),
        (
            "let i=0; while i<2 invariant i<=2; decreases i; {i=i+1;}",
            "strict decrease",
        ),
        ("let x=0; if arg(1) { x=1; } assert(x==0);", "assertion"),
        (
            "let a[2]; let i=0; while i<2 invariant i<=2; invariant forall j < i: a[j]==1; decreases 2-i; {a[0]=1; i=i+1;}",
            "invariant after",
        ),
        (
            "let a[2]; while 0 invariant forall j < 3: a[j]==0; decreases 1; {}",
            "bounds",
        ),
        (
            "let a[2]; while 0 invariant forall j < 2: a[j]==1; decreases 1; {}",
            "on entry",
        ),
        (
            "let a[2]; let i=0; while i<2 invariant i<=2; decreases 2-i; {a[i]=1; i=i+1;} assert(a[1]==0);",
            "assertion",
        ),
    ] {
        let e = gilt::runtime::verify(&format!("program {{ {body} }}")).unwrap_err();
        assert!(e.message.contains(label), "{body}: {}", e.message);
    }
}

#[test]
#[ignore = "requires Z3"]
fn nested_loops_and_quantified_bounds() {
    let src = r#"program {
        let a[4]; let i=0;
        while i<4
            invariant i<=4;
            invariant forall k < 4: k>=i || a[k]==k;
            decreases 4-i;
        {
            let j=0;
            while j<i invariant j<=i; decreases i-j; {j=j+1;}
            a[i]=j;
            i=i+1;
        }
        assert(a[3]==3);
        assert(arg(1)==0 || arg(1)/arg(1)==1);
        assert(arg(1)>=4 || a[arg(1)]==arg(1));
    }"#;
    let (_, proof) = gilt::runtime::verify(src).unwrap();
    assert_eq!(proof["loops"], 2);
}
