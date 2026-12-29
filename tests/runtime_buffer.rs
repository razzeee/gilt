use std::{fs, process::Command};

fn build(body: &str) -> tempfile::TempDir {
    build_program(&format!("program {{ {body} }}"))
}

fn build_program(source: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.gilt"), source).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir.path())
        .args(["runtime", "app.gilt", "--out", "out"])
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    dir
}

const PACKET_READER: &str = include_str!("../examples/packet_reuse.gilt");

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn build_both(source: &str) -> tempfile::TempDir {
    let dir = build_program(source);
    let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir.path())
        .args([
            "runtime",
            "app.gilt",
            "--backend",
            "direct",
            "--out",
            "direct",
        ])
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    dir
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn indexed_access_reports_the_failing_span_owner_bound_and_inputs() {
    let source = "// café\nprogram { budget(2); bytes a[1]; buffer b[1,2] {
        let i=arg(3); i=arg(2);
        slice h=if arg(1) { a[0,1] } else { b[0,1] } {
            h[0]=65; emit(h[i]); h[arg(4)]=66;
        }
        emit(b[arg(5)]);
    } else { return; } }";
    let dir = build_both(source);
    for (args, access, details, index, replay) in [
        (
            ["0", "2", "9", "0", "0"],
            "h[i]",
            "h",
            2,
            "arg(1)=0 arg(2)=2",
        ),
        (
            ["1", "0", "9", "3", "0"],
            "h[arg(4)]",
            "h",
            3,
            "arg(1)=1 arg(4)=3",
        ),
        (["0", "0", "9", "0", "1"], "b[arg(5)]", "b", 1, "arg(5)=1"),
    ] {
        let start = source.find(access).unwrap();
        let end = start + access.len();
        let owner = if args[0] == "1" { "a" } else { "b" };
        let borrow = if details == "h" {
            let at = source.find(&format!("{owner}[0,1]")).unwrap();
            format!(" (buffer `{owner}` borrowed at byte {at})")
        } else {
            String::new()
        };
        let expected = format!(
            "gilt: index out of range at bytes {start}..{end}: `{details}`{borrow} index={index} length=1 {replay}\n"
        );
        for backend in ["out", "direct"] {
            let run = Command::new(dir.path().join(backend).join("program"))
                .args(args)
                .output()
                .unwrap();
            assert_eq!(run.status.code(), Some(2), "{run:?}");
            assert_eq!(run.stderr, expected.as_bytes(), "{run:?}");
        }
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn computed_index_inputs_replay_in_argument_order_on_both_backends() {
    for (setup, index, replay) in [
        ("let i=1;", "arg(i)", "arg(1)=2"),
        ("let i=arg(1);", "arg(i)", "arg(1)=2 arg(2)=3"),
        ("let i=arg(1); let j=arg(i); i=1;", "j", "arg(1)=2 arg(2)=3"),
    ] {
        let source = format!(
            "program {{ bytes a[1]; {setup} slice shared h=a[0,1] {{ emit(h[{index}]); }} }}"
        );
        let dir = build_both(&source);
        for backend in ["out", "direct"] {
            let run = Command::new(dir.path().join(backend).join("program"))
                .args(["2", "3"])
                .output()
                .unwrap();
            assert_eq!(run.status.code(), Some(2), "{run:?}");
            assert!(
                String::from_utf8_lossy(&run.stderr).ends_with(&format!("length=1 {replay}\n")),
                "{run:?}"
            );
        }
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn loop_index_replay_keeps_accumulated_inputs_and_drops_replaced_inputs() {
    for (update, expected) in [
        ("j+arg(i)", "index=5 length=1 arg(1)=2 arg(2)=3\n"),
        ("arg(i)", "index=3 length=1 arg(2)=3\n"),
    ] {
        let dir = build_both(&format!(
            "program {{ bytes a[1]; let i=1; let j=0;
             while i<3 {{ j={update}; i=i+1; }} emit(a[j]); }}"
        ));
        for backend in ["out", "direct"] {
            let run = Command::new(dir.path().join(backend).join("program"))
                .args(["2", "3"])
                .output()
                .unwrap();
            assert_eq!(run.status.code(), Some(2), "{run:?}");
            assert!(
                run.stderr.ends_with(expected.as_bytes()),
                "{backend}: {run:?}"
            );
        }
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn nested_byte_reads_replay_the_selected_slice_and_index_inputs() {
    for (setup, index, replay) in [
        ("", "h[0]", "arg(1)=1"),
        ("let j=h[arg(2)];", "j", "arg(1)=1 arg(2)=0"),
    ] {
        let source = format!(
            "program {{ bytes a[1]; bytes b[1]; bytes c[1]; b[0]=2; c[0]=0;
             slice h=if arg(1) {{ b[0,1] }} else {{ c[0,1] }} {{
                 {setup} emit(a[{index}]);
             }} }}"
        );
        let dir = build_both(&source);
        let start = source.find(&format!("a[{index}]")).unwrap();
        let end = start + index.len() + 3;
        let expected = format!(
            "gilt: index out of range at bytes {start}..{end}: `a` index=2 length=1 {replay}\n"
        );
        for backend in ["out", "direct"] {
            let run = |selector| {
                Command::new(dir.path().join(backend).join("program"))
                    .args([selector, "0"])
                    .output()
                    .unwrap()
            };
            let valid = run("0");
            assert!(valid.status.success(), "{valid:?}");
            assert!(valid.stderr.is_empty());
            let failed = run("1");
            assert_eq!(failed.status.code(), Some(2), "{failed:?}");
            assert_eq!(failed.stderr, expected.as_bytes(), "{failed:?}");
        }
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn fixed_byte_stores_report_invalid_values_on_both_backends() {
    let source = "// café\nprogram { bytes a[1]; let i=arg(1); let value=arg(i); a[0]=value;
        slice shared s=a[0,1] { emit(s[0]); } }";
    let dir = build_both(source);
    for backend in ["out", "direct"] {
        let run = |value| {
            Command::new(dir.path().join(backend).join("program"))
                .args(["2", value])
                .output()
                .unwrap()
        };
        let valid = run("255");
        assert!(valid.status.success(), "{valid:?}");
        assert_eq!(valid.stdout, [255]);
        assert!(valid.stderr.is_empty());
        let invalid = run("256");
        assert_eq!(invalid.status.code(), Some(2), "{invalid:?}");
        assert!(invalid.stdout.is_empty());
        let at = source.find("a[0]=value").unwrap();
        assert_eq!(
            invalid.stderr,
            format!("gilt: invalid byte 256 at offset {at}\n").as_bytes()
        );
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn slice_writes_and_append_report_the_evaluated_byte_before_growth() {
    let source = "program { budget(1); buffer b[1,1] {
        slice s=b[0,1] { s[0]=arg(1)+1; }
        append(b,arg(2)) {} else { print(0); }
    } else { return; } }";
    let dir = build_both(source);
    for (args, site, value) in [
        (["255", "0"], "s[0]=", 256),
        (["0", "18446744073709551615"], "append(", u64::MAX),
    ] {
        let at = source.find(site).unwrap();
        for backend in ["out", "direct"] {
            let run = Command::new(dir.path().join(backend).join("program"))
                .args(args)
                .output()
                .unwrap();
            assert_eq!(run.status.code(), Some(2), "{run:?}");
            assert!(run.stdout.is_empty());
            assert_eq!(
                run.stderr,
                format!("gilt: invalid byte {value} at offset {at}\n").as_bytes()
            );
        }
    }
}

#[test]
fn unsupported_packet_proof_marks_the_budget_keyword() {
    let source = format!("// café 📦\n{PACKET_READER}");
    let error = gilt::runtime::verify(&source).unwrap_err();
    assert_eq!(error.code, "runtime-proof");
    assert_eq!(&source[error.start..error.end], "budget");
}

#[test]
fn legacy_packet_reader_retries_with_one_padding_byte() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("packet.proof"), PACKET_READER).unwrap();
    let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir.path())
        .args(["runtime", "packet.proof", "--backend", "c", "--out", "out"])
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    let run = Command::new(dir.path().join("out/program"))
        .args(["1", "17", "42", "91", "8", "9", "0"])
        .output()
        .unwrap();
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, [42, 17, 59, 0]);
}

fn copying_reply(first: bool, left: [u8; 2], right: [u8; 2]) -> Vec<u8> {
    let [kind, id] = if first { left } else { right };
    vec![id, kind, kind.wrapping_add(id)]
}

#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn packet_growth_matches_on_both_routes_and_failed_proofs_keep_output() {
    let dir = build_program(PACKET_READER);
    let build = |backend: &str, out: &str, verify: bool| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_gilt"));
        cmd.current_dir(dir.path()).args([
            "runtime",
            "app.gilt",
            "--backend",
            backend,
            "--out",
            out,
        ]);
        if verify {
            cmd.arg("--verify");
        }
        cmd.output().unwrap()
    };
    let direct = build("direct", "direct", false);
    assert!(direct.status.success(), "{direct:?}");
    for first in [false, true] {
        let [c, direct] = ["out", "direct"].map(|out| {
            let (left, right) = if first { (256, 91) } else { (17, 256) };
            Command::new(dir.path().join(out).join("program"))
                .args([u64::from(first), left, 42, right, 8, 0, 0].map(|n| n.to_string()))
                .output()
                .unwrap()
        });
        assert_eq!(c.status.code(), Some(2));
        assert!(c.stdout.is_empty());
        let at = if first { 57 } else { 141 };
        assert_eq!(
            c.stderr,
            format!("gilt: invalid byte 256 at offset {at}\n").as_bytes()
        );
        assert_eq!(direct, c);
        let reply = copying_reply(first, [255, 1], [91, 8]);
        for padding in [0, 1, 2, 3, 5, 9, u64::MAX] {
            for early in [false, true] {
                let [c, direct] = ["out", "direct"].map(|out| {
                    Command::new(dir.path().join(out).join("program"))
                        .args(
                            [u64::from(first), 255, 1, 91, 8, padding, u64::from(early)]
                                .map(|n| n.to_string()),
                        )
                        .output()
                        .unwrap()
                });
                let available = if first { 5 } else { 2 };
                let count = if padding <= available { padding } else { 1 };
                let mut expected = reply.clone();
                expected.resize(if early { 0 } else { 3 + count as usize }, 0);
                assert_eq!(c.status.code(), Some(0), "{c:?}");
                assert_eq!(c.stdout, expected);
                assert!(c.stderr.is_empty(), "{c:?}");
                assert_eq!(direct, c, "{first} {padding} {early}");
            }
        }
    }
    for (backend, out) in [("c", "out"), ("direct", "direct")] {
        let contents = || {
            fs::read_dir(dir.path().join(out))
                .unwrap()
                .map(|file| {
                    let file = file.unwrap();
                    (file.file_name(), fs::read(file.path()).unwrap())
                })
                .collect::<std::collections::BTreeMap<_, _>>()
        };
        let before = contents();
        for target in [out, "unpublished"] {
            let failure = build(backend, target, true);
            assert_eq!(failure.status.code(), Some(1), "{failure:?}");
            assert!(
                String::from_utf8_lossy(&failure.stdout).contains("dynamic buffer allocation"),
                "{failure:?}"
            );
            assert!(failure.stderr.is_empty(), "{failure:?}");
            assert_eq!(contents(), before);
            assert!(!dir.path().join("unpublished").exists());
        }
    }
}

#[test]
fn selected_packet_reply_matches_a_copying_reader() {
    let dir = build_program(PACKET_READER);
    for first in [false, true] {
        for [a, b, c, d] in [[17, 42, 91, 8], [255, 1, 0, 255]] {
            let expected = copying_reply(first, [a, b], [c, d]);
            let run = Command::new(dir.path().join("out/program"))
                .args([u8::from(first), a, b, c, d, 0, 0].map(|n| n.to_string()))
                .output()
                .unwrap();
            assert_eq!(run.status.code(), Some(0), "{run:?}");
            assert_eq!(run.stdout, expected);
            assert!(run.stderr.is_empty(), "{run:?}");
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn selected_packet_retries_growth_and_releases_each_allocation_once() {
    let dir = build_program(PACKET_READER);
    link_counted(&dir);
    for first in [false, true] {
        let reply = copying_reply(first, [17, 42], [91, 8]);
        for (padding, refuse, early, suffix, counts) in [
            ("0", "0", false, &[][..], "2 2 2\n"),
            ("2", "0", false, &[0, 0], "3 3 3\n"),
            ("2", "3", false, &[0], "4 3 3\n"),
            ("9", "0", false, &[0], "3 3 3\n"),
            ("9", "3", false, &[], "3 2 2\n"),
            ("2", "3", true, &[], "4 3 3\n"),
            ("2", "1", false, &[], "1 0 0\n"),
            ("2", "2", false, &[], "2 1 1\n"),
        ] {
            let run = Command::new(dir.path().join("counted"))
                .arg(if first { "1" } else { "0" })
                .args(["17", "42", "91", "8", padding])
                .arg(if early { "1" } else { "0" })
                .env("REFUSE", refuse)
                .output()
                .unwrap();
            let expected = if early || refuse == "1" || refuse == "2" {
                Vec::new()
            } else {
                [reply.as_slice(), suffix].concat()
            };
            assert_eq!(run.status.code(), Some(0), "{run:?}");
            assert_eq!(run.stdout, expected, "{run:?}");
            assert_eq!(run.stderr, counts.as_bytes(), "{run:?}");
        }
    }
}

#[test]
fn live_packet_header_blocks_growth_into_spare_capacity_on_either_owner() {
    let dir = tempfile::tempdir().unwrap();
    for owner in ["left", "right"] {
        for operation in ["reserve", "append"] {
            let source = PACKET_READER.replace(
                "let id = header[1];",
                &format!("{operation}({owner},1) {{}} else {{}} let id = header[1];"),
            );
            fs::write(dir.path().join("app.gilt"), source).unwrap();
            for verify in [false, true] {
                let mut cmd = Command::new(env!("CARGO_BIN_EXE_gilt"));
                cmd.current_dir(dir.path())
                    .args(["runtime", "app.gilt", "--out", "out"]);
                if verify {
                    cmd.arg("--verify");
                }
                let run = cmd.output().unwrap();
                assert!(!run.status.success(), "{run:?}");
                let diagnostic = format!("cannot resize `{owner}`");
                assert!(
                    String::from_utf8_lossy(&run.stderr).contains(&diagnostic)
                        || String::from_utf8_lossy(&run.stdout).contains(&diagnostic),
                    "{run:?}"
                );
                assert!(!dir.path().join("out").exists());
            }
        }
    }
}

#[test]
fn refusal_requires_a_buffer_failure_block() {
    for source in [
        "program { print(refusal()); }",
        "program { budget(1); buffer b[1,1] { print(refusal()); } else {} }",
        "program { budget(1); buffer b[2,1] {} else {} print(refusal()); }",
    ] {
        let error = gilt::runtime::emit(source).unwrap_err();
        assert_eq!(&source[error.start..error.end], "refusal");
        assert!(error.message.contains("failure block"), "{error:?}");
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn refusal_distinguishes_size_budget_and_nested_retry_on_both_backends() {
    let dir = build_both(
        "program { budget(4);
        buffer bad[3,2] {} else {
            print(refusal());
            buffer large[0,5] {} else { print(refusal()); }
            print(refusal());
        }
        buffer b[1,1] {
            b[0]=42;
            reserve(b,18446744073709551615) {} else { print(refusal()); }
            reserve(b,3) {} else { print(refusal()); }
            append(b,7) { print(b[0]); print(b[1]); } else { print(refusal()); }
            append(b,9) {} else { print(refusal()); }
        } else { return; }
    }",
    );
    for backend in ["out", "direct"] {
        let run = Command::new(dir.path().join(backend).join("program"))
            .output()
            .unwrap();
        assert!(run.status.success(), "{run:?}");
        assert!(run.stderr.is_empty(), "{run:?}");
        assert_eq!(run.stdout, b"1\n2\n1\n1\n2\n42\n7\n2\n");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn allocator_refusal_is_distinct_and_allows_retry() {
    let dir = build(
        "budget(4);
        buffer b[1,1] { reserve(b,1) {} else { print(refusal()); } } else { print(refusal()); }
        buffer retry[4,4] { print(capacity(retry)); } else { print(refusal()); }",
    );
    count_releases(
        &dir,
        &[
            ("0", "1", "3\n4\n", "2 1 1\n"),
            ("0", "2", "3\n4\n", "3 2 2\n"),
        ],
    );
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn impossible_mapping_preserves_the_budget_for_retry() {
    let dir = build_both(
        "program { budget(arg(1));
            buffer huge[0,arg(1)] { print(0); } else { print(refusal()); }
            buffer retry[1,1] { print(capacity(retry)); } else { print(refusal()); }
        }",
    );
    for backend in ["out", "direct"] {
        let run = Command::new(dir.path().join(backend).join("program"))
            .arg(u64::MAX.to_string())
            .output()
            .unwrap();
        assert!(run.status.success(), "{run:?}");
        assert_eq!(run.stdout, b"3\n1\n");
        assert!(run.stderr.is_empty(), "{run:?}");
    }
}

#[test]
fn bounded_buffer_checks_length_even_with_spare_capacity() {
    let dir = build(
        r#"budget(4);
        buffer packet[arg(1),arg(2)] {
            print("created");
            print(packet[arg(3)]);
            packet[arg(3)] = 255;
            print(packet[arg(3)]);
        } else { print("refused"); }"#,
    );
    for (args, status, stdout) in [
        (["4", "4", "3"], 0, "created\n0\n255\n"),
        (["2", "4", "2"], 2, "created\n"),
        (["0", "0", "0"], 2, "created\n"),
        (["0", "5", "0"], 0, "refused\n"),
        (["3", "2", "0"], 0, "refused\n"),
        (["1", "18446744073709551615", "0"], 0, "refused\n"),
    ] {
        let run = Command::new(dir.path().join("out/program"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(run.status.code(), Some(status), "{args:?}: {run:?}");
        assert_eq!(run.stdout, stdout.as_bytes(), "{args:?}");
        if status == 2 {
            assert!(String::from_utf8_lossy(&run.stderr).contains("index out of range"));
        }
    }
}

#[test]
fn append_grows_then_reuses_truncated_space() {
    let dir = build(
        r#"budget(3);
        buffer a[1,1] {
            a[0] = 42;
            append(a,255) {} else { return; }
            print(len(a)); print(capacity(a)); print(a[0]); print(a[1]);
            truncate(a,1);
            print(len(a)); print(capacity(a));
            if arg(1) { print(a[1]); }
            append(a,7) { print(a[0]); print(a[1]); } else { print("failed"); }
        } else { return; }"#,
    );
    for (arg, status, expected) in [
        ("0", 0, "2\n2\n42\n255\n1\n2\n42\n7\n"),
        ("1", 2, "2\n2\n42\n255\n1\n2\n"),
    ] {
        let run = Command::new(dir.path().join("out/program"))
            .arg(arg)
            .output()
            .unwrap();
        assert_eq!(run.status.code(), Some(status), "{run:?}");
        assert_eq!(run.stdout, expected.as_bytes());
    }
}

#[test]
fn resize_requires_an_unborrowed_live_owner() {
    for operation in [
        "append(a,1) {} else {}",
        "reserve(a,0) {} else {}",
        "truncate(a,1);",
    ] {
        let error = gilt::runtime::emit(&format!(
            "program {{ budget(2); buffer a[1,2] {{
                slice shared h = a[0,1] {{ {operation} print(h[0]); }}
            }} else {{}} }}"
        ))
        .unwrap_err();
        assert!(error.message.contains("cannot resize `a`"), "{error:?}");
        for body in [
            format!("let b = move(a); {operation}"),
            format!("files(1,2) {{ {operation} }}"),
        ] {
            assert!(
                gilt::runtime::emit(&format!(
                    "program {{ budget(2); buffer a[1,2] {{ {body} }} else {{}} }}"
                ))
                .is_err()
            );
        }
    }
}

#[test]
fn move_transfers_storage_and_requires_a_live_source_on_every_path() {
    let dir = build(
        r#"budget(2); buffer a[1,2] {
            a[0] = 17;
            if arg(1) { let b = move(a); print(b[0]); return; }
            let b = move(a);
            b[0] = 42;
            a = move(b);
            print(a[0]);
        } else { print("failed"); }"#,
    );
    for (arg, expected) in [("0", "42\n"), ("1", "17\n")] {
        let run = Command::new(dir.path().join("out/program"))
            .arg(arg)
            .output()
            .unwrap();
        assert!(run.status.success(), "{run:?}");
        assert_eq!(run.stdout, expected.as_bytes());
    }
    for body in [
        "let b = move(a); print(a[0]);",
        "let b = move(a); a[0] = 1;",
        "let b = move(a); let c = move(a);",
        "let b = move(a); buffer c = copy(a) {} else {}",
        "let b = move(a); slice h = a[0,1] {}",
        "if arg(1) { let b = move(a); } print(a[0]);",
        "buffer b = copy(a) { let c = move(a); } else {} print(a[0]);",
        "while arg(1) { let b = move(a); }",
    ] {
        let error = gilt::runtime::emit(&format!(
            "program {{ budget(1); buffer a[1,1] {{ {body} }} else {{}} }}"
        ))
        .unwrap_err();
        assert!(error.message.contains("`a` moved at byte"), "{error:?}");
    }
}

#[test]
fn conditional_move_can_be_reinitialized_after_the_join() {
    let dir = build(
        r#"budget(2); buffer a[1,1] {
            buffer b[1,1] {
                b[0] = 8;
                if arg(1) { let old = move(a); }
                a = move(b);
                buffer spare[1,1] { print(a[0]); } else { print("lost"); }
            } else { return; }
        } else { return; }"#,
    );
    for arg in ["0", "1"] {
        let run = Command::new(dir.path().join("out/program"))
            .arg(arg)
            .output()
            .unwrap();
        assert!(run.status.success(), "{run:?}");
        assert_eq!(run.stdout, b"8\n");
    }
}

#[test]
fn move_waits_for_the_last_borrow_and_slices_check_length() {
    let dir = build(
        r#"budget(2); buffer a[1,2] {
            slice header = a[0,arg(1)] {
                header[0] = 9;
                let b = move(a);
                print(b[0]);
            }
        } else { return; }"#,
    );
    for (count, status, stdout) in [("1", 0, "9\n"), ("2", 2, "")] {
        let run = Command::new(dir.path().join("out/program"))
            .arg(count)
            .output()
            .unwrap();
        assert_eq!(run.status.code(), Some(status), "{run:?}");
        assert_eq!(run.stdout, stdout.as_bytes());
    }
    for kind in ["", "shared"] {
        let source = format!(
            "program {{ budget(1); buffer a[1,1] {{ slice {kind} h = a[0,1] {{
                slice shared s = h[0,1] {{ let b = move(a); print(s[0]); }}
            }} }} else {{}} }}"
        );
        let error = gilt::runtime::emit(&source).unwrap_err();
        assert!(error.message.contains("cannot move `a`"), "{error:?}");
        assert!(error.message.contains("`h` borrowed at byte"));
        assert!(error.message.contains(&format!(
            "used again at byte {}",
            source.find("s[0]").unwrap()
        )));
    }
}

#[test]
fn bounded_buffer_requires_a_budget_and_a_scoped_owner() {
    for body in [
        "buffer a[0,0] {} else {}",
        "budget(0); budget(1);",
        "if 1 { budget(1); }",
        "budget(1); buffer a[1,1] {}",
        "budget(1); buffer a[1,1] { let b = a; } else {}",
        "budget(1); buffer a[1,1] { a = move(a); } else {}",
        "budget(1); buffer a[1,1] { files(1,2) { let b = move(a); } } else {}",
        "budget(1); buffer a[1,1] { scope { spawn t(x=0) { return len(a); } } } else {}",
        "budget(2); buffer a[1,1] { buffer b = copy(a) {
            slice shared h = a[0,1] { a = move(b); print(h[0]); }
        } else {} } else {}",
        "budget(1); buffer a[1,1] {} else { print(a[0]); }",
        "budget(1); buffer a[1,1] {} else {} print(a[0]);",
        "budget(1); files(1,2) { buffer a[1,1] {} else {} }",
    ] {
        assert!(
            gilt::runtime::emit(&format!("program {{ {body} }}")).is_err(),
            "{body}"
        );
    }
}

#[test]
fn bounded_buffer_rejects_unsupported_builds_before_publication() {
    let dir = tempfile::tempdir().unwrap();
    for (source, flags, message) in [
        (
            "program { budget(0); buffer a[0,0] {} else {} }",
            vec!["--verify"],
            "dynamic buffer allocation",
        ),
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        (
            "program { budget(2); buffer a[1,1] { buffer b=copy(a) {} else {} } else {} }",
            vec!["--backend", "direct"],
            "unsupported runtime statement",
        ),
    ] {
        fs::write(dir.path().join("app.proof"), source).unwrap();
        let run = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir.path())
            .args(["runtime", "app.proof", "--out", "out"])
            .args(flags)
            .output()
            .unwrap();
        assert!(!run.status.success(), "{run:?}");
        assert!(
            String::from_utf8_lossy(&run.stdout).contains(message)
                || String::from_utf8_lossy(&run.stderr).contains(message),
            "{run:?}"
        );
        assert!(!dir.path().join("out").exists());
    }
}

#[cfg(target_os = "linux")]
#[test]
fn append_refusal_leaves_the_original_bytes_available_for_retry() {
    let dir = build(
        r#"budget(3);
        buffer a[1,1] {
            a[0] = 33;
            append(a,77) { return; } else {
                print(len(a)); print(capacity(a)); print(a[0]);
                append(a,a[0]) { print(a[1]); return; } else { print("failed"); }
            }
        } else { return; }"#,
    );
    count_releases(&dir, &[("0", "2", "1\n1\n33\n33\n", "3 2 2\n")]);
}

#[cfg(target_os = "linux")]
#[test]
fn growth_refusal_preserves_the_owner_and_allows_a_smaller_retry() {
    let dir = build(
        r#"budget(6);
        buffer a[2,2] {
            a[0] = 17; a[1] = 42;
            reserve(a,arg(1)) { print("unexpected"); } else {
                print(len(a)); print(capacity(a)); print(a[0]); print(a[1]);
            }
            let b = move(a);
            reserve(b,2) { print(capacity(b)); } else {
                print(len(b)); print(capacity(b)); print(b[0]); print(b[1]);
            }
            append(b,7) { print(len(b)); print(capacity(b)); print(b[2]); }
            else { print("lost"); }
            print(b[0]); print(b[1]);
        } else { return; }
        buffer full[0,6] { print("released"); } else { print("leaked"); }"#,
    );
    let success = "2\n2\n17\n42\n4\n3\n4\n7\n17\n42\nreleased\n";
    count_releases(
        &dir,
        &[
            ("18446744073709551615", "0", success, "3 3 3\n"),
            ("3", "0", success, "3 3 3\n"),
            (
                "3",
                "2",
                "2\n2\n17\n42\n2\n2\n17\n42\n3\n3\n7\n17\n42\nreleased\n",
                "4 3 3\n",
            ),
        ],
    );
}

#[cfg(target_os = "linux")]
#[test]
fn copy_owns_independent_bytes_and_moves_release_once() {
    let dir = build(
        r#"budget(4);
        buffer a[1,2] {
            a[0] = 42;
            buffer b = copy(a) {
                b[0] = 7;
                print(a[0]);
                let c = move(b);
                print(c[0]);
                if arg(1) { return; }
                a = move(c);
            } else { print("refused"); }
            print(a[0]);
        } else { return; }
        buffer retry[4,4] { print("released"); } else { print("lost"); }"#,
    );
    count_releases(
        &dir,
        &[
            ("0", "0", "42\n7\n7\nreleased\n", "3 3 3\n"),
            ("1", "0", "42\n7\n", "2 2 2\n"),
            ("0", "2", "refused\n42\nreleased\n", "3 2 2\n"),
        ],
    );
}

#[cfg(target_os = "linux")]
#[test]
fn bounded_buffer_releases_each_allocation_on_return_and_refusal() {
    let dir = build(
        r#"budget(5);
        buffer outer[1,3] {
            outer[0] = 42;
            buffer inner[1,2] {
                buffer extra[1,1] { print("over budget"); } else { print("full"); }
                if arg(1) { return; }
            } else { print(outer[0]); return; }
        } else { print("failed"); return; }
        buffer retry[5,5] { print(retry[4]); } else { print("lost budget"); }"#,
    );
    count_releases(
        &dir,
        &[
            ("0", "0", "full\n0\n", "3 3 3\n"),
            ("1", "0", "full\n", "2 2 2\n"),
            ("0", "1", "failed\n", "1 0 0\n"),
            ("0", "2", "42\n", "2 1 1\n"),
            ("0", "3", "full\nlost budget\n", "3 2 2\n"),
        ],
    );
}

#[cfg(target_os = "linux")]
#[test]
fn task_inputs_release_once_on_join_cancel_return_and_failure() {
    let dir = build(
        "budget(4);
        buffer a[1,2] { buffer b[1,2] {
            a[0] = 40;
            scope {
                spawn first(x = move(a)) {
                    x[0] = x[0] + capacity(x);
                    yield;
                    print(x[0]);
                    return len(x);
                }
                spawn second(y = move(b)) { assert(arg(1) != 3); assert(arg(1) != 2); return y[0]; }
                if arg(1) == 1 { return; }
                let result = join(first);
                assert(result == 1);
                buffer retry[4,4] {} else { assert(0); }
            }
        } else { assert(0); } } else { assert(0); }",
    );
    count_releases(
        &dir,
        &[("0", "0", "42\n", "3 3 3\n"), ("1", "0", "42\n", "2 2 2\n")],
    );
    check_failed_transfers(
        &dir,
        "2",
        "assertion failed: assert(arg(1)!=2) arg(1)=2",
        "cancelled",
        "failed",
    );
    let dir = build(
        "budget(1); buffer a[1,1] { scope {
            spawn pending(x = move(a)) { assert(0); return x[0]; }
            cancel(pending); cancel(pending);
            buffer retry[1,1] {} else { assert(0); }
        } } else { assert(0); }",
    );
    count_releases(&dir, &[("0", "0", "", "2 2 2\n")]);
    let dir = build(
        "budget(1); buffer packet[1,1] {
            packet[0] = 21;
            scope {
                spawn first(x = share(packet)) { yield; return x[0]; }
                spawn second(y = share(packet)) { return y[0]; }
                let a = join(first);
                let b = join(second);
                packet[0] = a + b;
            }
            print(packet[0]);
        } else { assert(0); }",
    );
    count_releases(&dir, &[("0", "0", "42\n", "1 1 1\n")]);
}

#[cfg(target_os = "linux")]
#[test]
fn channel_cleanup_releases_each_accepted_or_waiting_buffer_once() {
    let dir = build(
        "budget(2); buffer a[1,1] { buffer b[1,1] { buffer out[0,0] {
            b[0] = 92;
            scope {
                channel q[1];
                send first(q,move(a));
                send second(q,move(b));
                if arg(1) == 1 { return; }
                assert(arg(1) != 2);
                cancel(second);
                cancel(second);
                let result = join(second,out);
                assert(result == 3);
                print(out[0]);
            }
        } else { assert(0); } } else { assert(0); } } else { assert(0); }",
    );
    count_releases(
        &dir,
        &[("0", "0", "92\n", "2 2 2\n"), ("1", "0", "", "2 2 2\n")],
    );
    check_failed_transfers(&dir, "2", "assertion failed", "succeeded", "cancelled");
}

#[cfg(target_os = "linux")]
#[test]
fn deadline_releases_the_accepted_buffer_and_the_blocked_senders_input() {
    let dir = build(
        "import std.v1.clock;
        budget(2); buffer a[1,1] { buffer b[1,1] {
            let end = clock.deadline_ns(4);
            scope(end) {
                channel q[1];
                send first(q,move(a));
                send second(q,move(b));
                let result = poll(second);
            }
        } else { assert(0); } } else { assert(0); }",
    );
    link_counted(&dir);
    check_failed_transfers(&dir, "0", "deadline expired", "succeeded", "expired");
}

#[cfg(target_os = "linux")]
#[test]
fn replay_divergence_at_sender_wakeup_releases_both_buffers() {
    let dir = build(
        "budget(2); buffer a[1,1] { buffer b[1,1] { buffer out[0,0] {
            scope {
                channel q[1];
                send first(q,move(a));
                send second(q,move(b));
                let result = receive(q,out);
            }
        } else { assert(0); } } else { assert(0); } } else { assert(0); }",
    );
    link_counted_with(&dir, &["-DGILT_TASK_TRACE=64", "-Wl,--wrap=_Exit"]);
    fs::write(
        dir.path().join("events"),
        "spawn 0\nrun 0\nsent 0\nsucceeded 0\nspawn 1\nrun 1\nwait 1\nreceived 0\ncomplete\n",
    )
    .unwrap();
    let run = Command::new(dir.path().join("counted"))
        .current_dir(dir.path())
        .env("REFUSE", "0")
        .env("GILT_TASK_REPLAY", "events")
        .output()
        .unwrap();
    assert_eq!(run.status.code(), Some(3), "{run:?}");
    assert_eq!(
        run.stderr,
        b"gilt: task trace diverged at event 9: expected end, got wake 1\n2 2 2\n"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn parent_failure_and_expiry_release_both_transferred_buffers() {
    let dir = build(
        "import std.v1.clock;
        budget(2);
        buffer a[1,1] { buffer b[1,1] {
            let end = clock.deadline_ns(3);
            scope(end) {
                spawn first(x = move(a)) { yield; return x[0]; }
                spawn second(y = move(b)) { return y[0]; }
                assert(arg(1));
            }
        } else { assert(0); } } else { assert(0); }",
    );
    link_counted(&dir);
    check_failed_transfers(&dir, "0", "assertion failed", "cancelled", "cancelled");
    check_failed_transfers(&dir, "1", "deadline expired", "expired", "expired");
}

#[cfg(target_os = "linux")]
#[test]
fn replay_divergence_releases_running_and_pending_inputs_once() {
    let dir = build(
        "budget(2);
        buffer a[1,1] { buffer b[1,1] {
            scope {
                spawn first(x = move(a)) { yield; return x[0]; }
                spawn second(y = move(b)) { return y[0]; }
            }
        } else { assert(0); } } else { assert(0); }",
    );
    link_counted_with(&dir, &["-DGILT_TASK_TRACE=64", "-Wl,--wrap=_Exit"]);
    fs::write(
        dir.path().join("events"),
        "spawn 0\nspawn 1\nrun 0\ncomplete\n",
    )
    .unwrap();
    let run = Command::new(dir.path().join("counted"))
        .current_dir(dir.path())
        .env("REFUSE", "0")
        .env("GILT_TASK_REPLAY", "events")
        .output()
        .unwrap();
    assert_eq!(run.status.code(), Some(3), "{run:?}");
    assert_eq!(
        run.stderr,
        b"gilt: task trace diverged at event 4: expected end, got yield 0\n2 2 2\n"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn parent_can_replace_a_buffer_while_the_child_owns_the_original() {
    let dir = build(
        "budget(3);
        buffer packet[1,2] { buffer replacement[1,1] {
            packet[0] = 40;
            scope {
                spawn first(x = move(packet)) { return x[0] + capacity(x); }
                packet = move(replacement);
                packet[0] = 7;
                let result = join(first);
                print(result);
                print(packet[0]);
                buffer retry[2,2] {} else { assert(0); }
            }
        } else { assert(0); } } else { assert(0); }",
    );
    count_releases(&dir, &[("0", "0", "42\n7\n", "3 3 3\n")]);
}

#[cfg(target_os = "linux")]
fn check_failed_transfers(
    dir: &tempfile::TempDir,
    arg: &str,
    error: &str,
    first: &str,
    second: &str,
) {
    let failed = Command::new(dir.path().join("counted"))
        .arg(arg)
        .env("REFUSE", "0")
        .output()
        .unwrap();
    assert_eq!(failed.status.code(), Some(2), "{failed:?}");
    assert!(failed.stdout.is_empty());
    assert_eq!(
        failed.stderr,
        format!("gilt: {error}\ntask 0: {first}\ntask 1: {second}\n2 2 2\n").as_bytes()
    );
}

#[cfg(target_os = "linux")]
fn link_counted(dir: &tempfile::TempDir) {
    link_counted_with(dir, &[]);
}

#[cfg(target_os = "linux")]
fn link_counted_with(dir: &tempfile::TempDir, flags: &[&str]) {
    fs::write(
        dir.path().join("counts.c"),
        r#"#include <stdio.h>
#include <stdlib.h>
#include <time.h>
int __wrap_clock_gettime(clockid_t id, struct timespec *out) {
    static long tick;
    *out = (struct timespec){0,tick++};
    return 0;
}
void *__real_calloc(size_t,size_t);
void __real_free(void *);
static unsigned attempts, allocations, releases;
static void *live[8];
static size_t used;
void *__wrap_calloc(size_t n,size_t size) {
    if (++attempts == atoi(getenv("REFUSE"))) return NULL;
    void *p = __real_calloc(n,size);
    if (p) {
        if (used == sizeof live / sizeof *live) abort();
        live[used++] = p;
        allocations++;
    }
    return p;
}
void __wrap_free(void *p) {
    if (p) {
        size_t i = 0;
        while (i < used && live[i] != p) i++;
        if (i == used) abort();
        live[i] = live[--used];
        releases++;
    }
    __real_free(p);
}
__attribute__((destructor)) static void report(void) {
    if (used) abort();
    fprintf(stderr,"%u %u %u\n",attempts,allocations,releases);
}
#ifdef GILT_TASK_TRACE
_Noreturn void __real__Exit(int);
void __wrap__Exit(int status) {
    report();
    __real__Exit(status);
}
#endif
"#,
    )
    .unwrap();
    let link = Command::new("gcc")
        .current_dir(dir.path())
        .args(flags)
        .args([
            "out/program.c",
            "counts.c",
            "-Wl,--wrap=calloc,--wrap=free,--wrap=clock_gettime",
            "-o",
            "counted",
        ])
        .output()
        .unwrap();
    assert!(link.status.success(), "{link:?}");
}

#[cfg(target_os = "linux")]
fn count_releases(dir: &tempfile::TempDir, cases: &[(&str, &str, &str, &str)]) {
    link_counted(dir);
    for &(early, refuse, stdout, counts) in cases {
        let run = Command::new(dir.path().join("counted"))
            .arg(early)
            .env("REFUSE", refuse)
            .output()
            .unwrap();
        assert!(run.status.success(), "{run:?}");
        assert_eq!(run.stdout, stdout.as_bytes());
        assert_eq!(run.stderr, counts.as_bytes(), "{run:?}");
    }
}
