use std::{fs, process::Command};

fn run(body: &str) -> std::process::Output {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("tasks.gilt"),
        format!("program {{ {body} }}"),
    )
    .unwrap();
    let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir.path())
        .args(["runtime", "tasks.gilt", "--out", "out"])
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    Command::new(dir.path().join("out/program"))
        .current_dir(dir.path())
        .args(["tasks.gilt", "scope"])
        .output()
        .unwrap()
}

#[test]
fn nested_task_inputs_transfer_independent_owners_and_copy_scalars() {
    let result = run("budget(3);
        buffer a[1,1] { buffer b[1,1] { buffer c[1,1] {
            a[0] = 10; b[0] = 20; c[0] = 11;
            scope {
                spawn pair(Pair { left: x, right: y } =
                           Pair { right: move(b), left: move(a) }) {
                    x[0] = x[0] * 2 + y[0]; yield; return x[0];
                }
                spawn one(Some(Item { data: z, delta: n }) =
                          Some(Item { data: move(c), delta: 1 })) {
                    z[0] = z[0] + n; return z[0];
                }
                let first = join(pair);
                let second = join(one);
                print(first + second);
            }
            buffer reused[3,3] {} else { assert(0); }
        } else { assert(0); } } else { assert(0); } } else { assert(0); }");
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"52\n");
}

#[test]
fn named_task_values_snapshot_scalars_and_transfer_nested_owners() {
    let result = run("record Item { data: buffer, delta: u64 }
        enum Job { Send(Item), Retry(Item) }
        budget(1);
        buffer packet[1,1] {
            packet[0] = 4;
            let n = 2;
            let item = Item { delta: n, data: move(packet) };
            let job = Send(move(item));
            n = 9;
            scope {
                spawn writer(Send(Item { data: x, delta: y }) = move(job)) {
                    yield; return x[0] * 10 + y;
                }
                let result = join(writer);
                print(result);
            }
            buffer reused[1,1] {} else { assert(0); }
        } else { assert(0); }");
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"42\n");
}

#[test]
fn task_patterns_check_declared_constructors_fields_and_bindings() {
    for (pattern, value) in [
        ("Send(Pair { a: x, b: y })", "Retry(Pair { a: 1, b: 2 })"),
        ("Send(Pair { a: x, b: y })", "Send(Other { a: 1, b: 2 })"),
        ("Send(Pair { a: x })", "Send(Pair { a: 1 })"),
        ("Pair { a: x, b: y }", "Pair { a: 1, a: 2 }"),
        ("Pair { a: x, c: y }", "Pair { a: 1, c: 2 }"),
        ("Pair { a: x, a: y }", "Pair { a: 1, b: 2 }"),
        ("Pair { a: x, b: x }", "Pair { a: 1, b: 2 }"),
        ("Pair { a: x, b: y }", "move(job)"),
        ("Retry(Pair { a: x, b: y })", "move(job)"),
        ("Send(Pair { a: x })", "move(job)"),
        ("Send(Pair { a: x, b: y, c: z })", "move(job)"),
        ("Job { a: x }", "Job { a: 1 }"),
        ("Pair(x)", "Pair(1)"),
        ("move(x)", "move(1)"),
        ("share(x)", "share(1)"),
    ] {
        let source = format!(
            "program {{
            record Pair {{ a: u64, b: u64 }}
            record Other {{ a: u64, b: u64 }}
            enum Job {{ Send(Pair), Retry(Pair) }}
            let job = Send(Pair {{ a: 1, b: 2 }});
            scope {{ spawn h({pattern} = {value}) {{ return x; }} }}
        }}"
        );
        let err = gilt::runtime::emit(&source).expect_err(&source);
        assert!(err.start >= source.find("spawn").unwrap(), "{err:?}");
        if value == "move(job)" {
            assert_eq!(&source[err.start..err.end], pattern);
            if pattern.starts_with("Retry") {
                assert!(err.message.contains("Send") && err.message.contains("Retry"));
            }
        }
    }
}

#[test]
fn stored_shared_reborrow_cannot_keep_an_exclusive_slice_live_across_join() {
    let source = "program {
        record Item { data: shared }
        enum Job { Read(Item) }
        bytes packet[1];
        slice window = packet[0,1] {
            slice shared tail = window[0,1] {
                let job = Read(Item { data: share(tail) });
                scope {
                    spawn first(x = 1) { yield; return x; }
                    let n = join(first);
                    spawn reader(Read(Item { data: y }) = move(job)) { return y[0]; }
                }
            }
        }
    }";
    let err = gilt::runtime::emit(source).unwrap_err();
    assert_eq!(&source[err.start..err.end], "join");
    for detail in [
        "packet",
        "window",
        "tail",
        &format!("byte {}", source.find("tail)").unwrap()),
    ] {
        assert!(err.message.contains(detail), "{err:?}");
    }
}

#[test]
fn return_before_cancellation_checks_pending_reborrows() {
    let source = "program {
        bytes packet[1];
        slice window = packet[0,1] {
            slice shared tail = window[0,1] {
                scope {
                    spawn reader(Read(data) = Read(share(tail))) { return data[0]; }
                    if arg(1) { return; }
                    cancel(reader);
                }
            }
        }
    }";
    let err = gilt::runtime::emit(source).unwrap_err();
    assert_eq!(err.start, source.find("return;").unwrap());
    assert_eq!(&source[err.start..err.end], "return");
    for detail in [
        "packet",
        "window",
        "tail",
        &format!("byte {}", source.find("slice window").unwrap()),
        &format!("byte {}", source.find("tail)").unwrap()),
    ] {
        assert!(err.message.contains(detail), "{err:?}");
    }
    gilt::runtime::emit(&source.replace("if arg(1) { return; }", "")).unwrap();
}

#[test]
fn a_payload_retained_on_any_reachable_path_keeps_its_reader() {
    let source = |branch: &str, action: &str| {
        format!(
            "program {{
            enum Job {{ Read(shared) }}
            bytes packet[1];
            let job = Read(share(packet));
            {branch}
            {action}
        }}"
        )
    };
    let take = "let consumed = move(job);";
    let write = "packet[0] = 1;";
    for branch in [
        format!("if arg(1) {{ {take} }}"),
        format!("if arg(1) {{}} else {{ {take} }}"),
        format!("while arg(1) {{ {take} return; }}"),
    ] {
        let program = source(&branch, write);
        let err = gilt::runtime::emit(&program).unwrap_err();
        assert_eq!(err.start, program.find(write).unwrap());
        let capture = program.find("packet)").unwrap();
        assert!(
            err.message.contains(&format!("`packet` at byte {capture}")),
            "{err:?}"
        );
    }
    let program = source(&format!("if arg(1) {{ {take} }}"), "let again = move(job);");
    let err = gilt::runtime::emit(&program).unwrap_err();
    assert!(err.message.contains("`job` moved"), "{err:?}");
    for other in [take, "return;"] {
        let branch = format!("if arg(1) {{ {take} }} else {{ {other} }}");
        gilt::runtime::emit(&source(&branch, write)).unwrap();
    }
}

#[test]
fn nested_moves_consume_each_owner_and_keep_shared_roots_until_join() {
    let body = "record Item { data: buffer, delta: shared }
        enum Job { Send(Item) }
        bytes add[1]; add[0] = 2;
        budget(1);
        buffer packet[1,1] {
            packet[0] = 40;
            let item = Item { data: move(packet), delta: share(add) };
            let job = Send(move(item));
            scope {
                spawn writer(Send(Item { data: x, delta: y }) = move(job)) {
                    x[0] = x[0] + y[0]; return x[0];
                }
                let result = join(writer);
                add[0] = 0;
                print(result);
            }
        } else { assert(0); }";
    let result = run(body);
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"42\n");
    for (before, conflict, owner) in [
        ("let job", "print(packet[0]);", "packet"),
        ("scope", "let again = Send(move(item));", "item"),
        ("let result", "let again = move(job);", "job"),
        ("let job", "add[0] = 0;", "add"),
        ("scope", "add[0] = 0;", "add"),
        ("let result", "add[0] = 0;", "add"),
        ("x[0] =", "y[0] = 0;", "add"),
    ] {
        let source = format!(
            "program {{ {} }}",
            body.replace(before, &format!("{conflict} {before}"))
        );
        let err = gilt::runtime::emit(&source).unwrap_err();
        let site = source.find(&format!("{owner})")).unwrap();
        assert!(
            err.message.contains(owner) && err.message.contains(&format!("byte {site}")),
            "{err:?}"
        );
        let start = source.find(conflict).unwrap();
        assert!(
            (start..start + conflict.len()).contains(&err.start),
            "{err:?}"
        );
    }
}

#[test]
fn multiple_moved_inputs_are_released_on_cancel_failure_and_drain() {
    for (child, action, output) in [
        ("assert(0);", "cancel(h);", b"".as_slice()),
        ("print(x[0] * 10 + y[0]);", "", b"42\n"),
        ("assert(0);", "", b""),
    ] {
        let result = run(&format!(
            "record Pair {{ a: buffer, b: buffer }}
            budget(3);
            buffer a[1,1] {{ buffer b[1,2] {{
                a[0] = 4; b[0] = 2;
                let pair = Pair {{ b: move(b), a: move(a) }};
                scope {{
                    spawn h(Pair {{ a: x, b: y }} = move(pair)) {{ {child} return x[0]; }}
                    {action}
                }}
                buffer reused[3,3] {{
                    buffer extra[1,1] {{ assert(0); }} else {{}}
                }} else {{ assert(0); }}
            }} else {{ assert(0); }} }} else {{ assert(0); }}"
        ));
        assert_eq!(result.stdout, output);
        if action.is_empty() && child == "assert(0);" {
            assert_eq!(result.status.code(), Some(2));
            assert_eq!(
                result.stderr,
                b"gilt: assertion failed: assert(0)\ntask 0: failed\n"
            );
        } else {
            assert!(result.status.success(), "{result:?}");
        }
    }
}

#[test]
fn nested_writable_views_report_both_borrows_and_the_root() {
    let source = "program { bytes packet[3];
        slice outer = packet[0,3] {
            slice left = outer[0,2] {
                slice right = outer[arg(1),2] {
                    scope {
                        spawn work(Some(Pair { a: x, b: y }) =
                                   Some(Pair { a: move(left), b: move(right) })) {
                            x[0] = 1; y[0] = 2; return x[0];
                        }
                    }
                }
            }
        }
    }";
    let err = gilt::runtime::emit(source).unwrap_err();
    assert_eq!(err.start, source.find("left)").unwrap(), "{err:?}");
    for name in ["left", "right", "outer"] {
        let borrow = source.find(&format!("slice {name}")).unwrap();
        assert!(err.message.contains(name), "{err:?}");
        assert!(err.message.contains(&format!("byte {borrow}")), "{err:?}");
    }
    assert!(err.message.contains("packet"), "{err:?}");
}

#[test]
fn nested_aliases_conflict_in_either_capture_order() {
    for fields in [
        "read: Some(share(view)), write: move(packet)",
        "write: move(packet), read: Some(share(view))",
    ] {
        let source = format!(
            "program {{ budget(1); buffer packet[1,1] {{
                slice shared view = packet[0,1] {{
                    scope {{
                        spawn work(Job {{ read: Some(x), write: y }} = Job {{ {fields} }}) {{
                            y[0] = x[0]; return y[0];
                        }}
                    }}
                }}
            }} else {{}} }}"
        );
        let err = gilt::runtime::emit(&source).unwrap_err();
        assert_eq!(err.start, source.find("packet)").unwrap(), "{err:?}");
        let read = source.find("view)").unwrap();
        for detail in ["packet", "view", &format!("byte {read}")] {
            assert!(err.message.contains(detail), "{err:?}");
        }
    }
}

#[test]
fn nested_readers_keep_every_owner_shared_until_cancellation() {
    let body = "bytes a[1]; bytes b[1]; scope {
        spawn reader(Pair { left: x, right: Some(y) } =
                     Pair { left: share(a), right: Some(share(b)) }) {
            return x[0] + y[0];
        }
        cancel(reader);
        a[0] = 20; b[0] = 22;
        print(a[0] + b[0]);
    }";
    let result = run(body);
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"42\n");
    for owner in ["a", "b"] {
        let conflict = format!("{owner}[0] = 1;");
        let source = format!(
            "program {{ {} }}",
            body.replace("cancel(reader);", &conflict)
        );
        let err = gilt::runtime::emit(&source).unwrap_err();
        assert_eq!(err.start, source.find(&conflict).unwrap(), "{err:?}");
        let read = source.find(&format!("{owner})")).unwrap();
        assert!(
            err.message.contains(&format!("`{owner}` at byte {read}")),
            "{err:?}"
        );
    }
}

#[test]
fn nested_exclusive_capture_names_the_view_and_original_owner() {
    let source = "program { bytes packet[3];
        slice middle = packet[1,2] {
            slice tail = middle[1,1] {
                scope {
                    spawn reader(Ok(Item { data: x }) =
                                 Ok(Item { data: share(tail) })) { return x[0]; }
                }
            }
        }
    }";
    let err = gilt::runtime::emit(source).unwrap_err();
    assert_eq!(err.start, source.find("tail)").unwrap());
    let borrow = source.find("slice tail").unwrap();
    for detail in ["packet", "middle", "tail", &format!("byte {borrow}")] {
        assert!(err.message.contains(detail), "{err:?}");
    }
}

#[test]
fn overlapping_writable_inputs_identify_both_slices_and_the_owner() {
    for (range, first_capture, second_capture) in [
        ("1", "left", "right"),
        ("arg(1)", "left", "right"),
        ("arg(1)", "right", "left"),
    ] {
        let source = format!(
            "program {{ bytes packet[3];
            slice left = packet[0,2] {{
                slice right = packet[{range},2] {{
                    scope {{
                        spawn first(x = move({first_capture})) {{ x[0] = 1; return x[0]; }}
                        spawn second(y = move({second_capture})) {{ y[0] = 2; return y[0]; }}
                    }}
                }}
            }}
        }}"
        );
        let err = gilt::runtime::emit(&source).unwrap_err();
        let second = source.rfind("packet[").unwrap();
        let capture = source.find(&format!("{first_capture})")).unwrap();
        assert!(err.start == second || err.start == capture, "{err:?}");
        let first = source.find("slice left").unwrap();
        for detail in ["left", "right", "packet", &format!("byte {first}")] {
            assert!(err.message.contains(detail), "{err:?}");
        }
        if err.start == capture {
            let other = source.find("slice right").unwrap();
            assert!(err.message.contains(&format!("byte {other}")), "{err:?}");
        }
    }
    let source = "program { bytes packet[3];
        slice left = packet[0,1] {
            slice right = packet[1,2] {
                scope { spawn first(x = move(left)) { return x[0]; } }
            }
        }
    }";
    let err = gilt::runtime::emit(source).unwrap_err();
    assert_eq!(err.start, source.find("left)").unwrap());
    assert!(!err.message.contains("right"), "{err:?}");
}

#[test]
fn overlapping_siblings_identify_both_slices_and_the_root_owner() {
    for (first, second) in [("left", "right"), ("right", "left")] {
        let source = format!(
            "program {{ bytes packet[3];
                slice outer = packet[0,3] {{
                    slice left = outer[0,2] {{
                        slice right = outer[1,2] {{
                            scope {{
                                spawn first(x = move({first})) {{ x[0] = 1; return x[0]; }}
                                spawn second(y = move({second})) {{ y[0] = 2; return y[0]; }}
                            }}
                        }}
                    }}
                }}
            }}"
        );
        let err = gilt::runtime::emit(&source).unwrap_err();
        let borrow = source.find("outer[1,2]").unwrap();
        let capture = source.find(&format!("{first})")).unwrap();
        assert!(err.start == borrow || err.start == capture, "{err:?}");
        for name in [first, second, "outer", "packet"] {
            assert!(err.message.contains(&format!("`{name}`")), "{err:?}");
        }
    }
}

#[test]
fn nested_writable_inputs_identify_both_borrows_and_the_root_owner() {
    for (first, second) in [("left", "right"), ("right", "left")] {
        let source = format!(
            "program {{ bytes packet[3];
                slice left = packet[0,2] {{
                    slice right = left[0,1] {{
                        scope {{
                            spawn first(x = move({first})) {{ return x[0]; }}
                            spawn second(y = move({second})) {{ return y[0]; }}
                        }}
                    }}
                }}
            }}"
        );
        let err = gilt::runtime::emit(&source).unwrap_err();
        assert_eq!(err.start, source.find(&format!("{first})")).unwrap());
        assert!(err.message.contains("`packet`"), "{err:?}");
        for name in [first, second] {
            let borrow = source.find(&format!("slice {name}")).unwrap();
            assert!(err.message.contains(&format!("`{name}`")), "{err:?}");
            assert!(err.message.contains(&format!("byte {borrow}")), "{err:?}");
        }
    }
}

#[test]
fn nested_transfers_exclude_disjoint_branches_of_the_same_owner() {
    for (first, second) in [("outer", "leaf"), ("leaf", "outer")] {
        let source = format!(
            "program {{ bytes packet[6];
                slice outer = packet[1,4] {{
                    slice middle = outer[1,2] {{
                        slice leaf = middle[0,1] {{
                            slice sibling = packet[5,1] {{
                                slice cousin = sibling[0,1] {{
                                    scope {{
                                        spawn first(x = move({first})) {{ return x[0]; }}
                                        spawn second(y = move({second})) {{ return y[0]; }}
                                    }}
                                }}
                            }}
                        }}
                    }}
                }}
            }}"
        );
        let err = gilt::runtime::emit(&source).unwrap_err();
        assert_eq!(err.start, source.find(&format!("{first})")).unwrap());
        for name in ["packet", "outer", "middle", "leaf"] {
            assert!(err.message.contains(&format!("`{name}`")), "{err:?}");
        }
        for name in ["sibling", "cousin"] {
            assert!(!err.message.contains(name), "{err:?}");
        }
    }
}

#[test]
fn shared_captures_reject_writes_through_either_side_of_a_selected_view() {
    for (body, target) in [
        ("spawn h(x = share(view)) { x[0] = 0; return x[0]; }", "x"),
        ("spawn h(x = share(view)) { return x[0]; } a[0] = 0;", "a"),
        ("spawn h(x = share(view)) { return x[0]; } b[0] = 0;", "b"),
        (
            "spawn h(x = share(view)) { return x[0]; } slice w = b[0,1] { w[0] = 0; }",
            "b",
        ),
    ] {
        let source = format!(
            "program {{ bytes a[1]; bytes b[1];
            slice shared view = if arg(1) {{ a[0,1] }} else {{ b[0,1] }} {{
                scope {{ {body} }}
            }}
        }}"
        );
        let err = gilt::runtime::emit(&source).unwrap_err();
        assert_eq!(&source[err.start..err.end], target, "{err:?}");
        let site = source.find("view)").unwrap();
        assert!(
            err.message.contains(&format!("`view` at byte {site}")),
            "{err:?}"
        );
        if target == "x" {
            assert!(
                err.message.contains("`a`") && err.message.contains("`b`"),
                "{err:?}"
            );
        }
    }
}

#[test]
fn exclusive_borrows_cannot_escape_into_a_child_or_span_a_suspension() {
    for (body, token) in [
        ("spawn h(x = move(window)) { return x[0]; }", "window"),
        ("spawn h(x = share(window)) { return x[0]; }", "window"),
        (
            "spawn h(x = 1) { yield; return x; } let n = join(h);",
            "join",
        ),
        ("spawn h(x = 1) { yield; return x; }", "}"),
    ] {
        let source = format!(
            "program {{ bytes packet[1];
            slice window = packet[0,1] {{
                scope {{ {body} }}
                print(window[0]);
            }}
        }}"
        );
        let err = gilt::runtime::emit(&source).unwrap_err();
        assert_eq!(&source[err.start..err.end], token, "{err:?}");
        let borrow = source.find("slice").unwrap();
        assert!(
            err.message.contains("packet")
                && err.message.contains("window")
                && err.message.contains(&format!("byte {borrow}")),
            "{err:?}"
        );
        if matches!(token, "join" | "}") {
            let last = source.rfind("window").unwrap();
            assert!(err.message.contains(&format!("byte {last}")), "{err:?}");
        }
    }
    let source = "program { bytes packet[1]; slice window = packet[0,1] {
        scope { spawn h(x = window[0]) { yield; return x; } let n = join(h); }
    } }";
    gilt::runtime::emit(source).unwrap();
}

#[test]
fn shared_task_inputs_protect_their_owners_until_the_last_reader_finishes() {
    let result = run("budget(2); buffer packet[2,2] {
        packet[1] = 21;
        slice shared tail = packet[1,1] {
            scope {
                spawn first(x = share(tail)) { yield; return x[0]; }
                spawn second(y = share(packet)) { return y[1]; }
                let a = join(first);
                let b = join(second);
                packet[1] = a + b;
            }
        }
        print(packet[1]);
    } else { assert(0); }");
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"42\n");

    for conflict in [
        "packet[0] = 0;",
        "spawn writer(z = move(packet)) { return z[0]; }",
        "let next = move(packet);",
    ] {
        let source = format!(
            "program {{ budget(1); buffer packet[1,1] {{
            slice shared view = packet[0,1] {{
                scope {{
                    spawn first(x = share(packet)) {{ return x[0]; }}
                    spawn second(y = share(view)) {{ return y[0]; }}
                    let a = join(first);
                    {conflict}
                }}
            }}
        }} else {{}} }}"
        );
        let err = gilt::runtime::emit(&source).unwrap_err();
        assert_eq!(err.start, source.rfind("packet").unwrap(), "{err:?}");
        let site = source.find("view)").unwrap();
        assert!(
            err.message.contains("packet")
                && err.message.contains(&format!("`view` at byte {site}")),
            "{err:?}"
        );
    }
}

#[test]
fn a_child_move_consumes_the_owner_at_spawn() {
    for access in [
        "print(packet[0]);",
        "packet[0] = 1;",
        "spawn second(y = move(packet)) { return y[0]; }",
        "print(len(packet));",
    ] {
        let source = format!(
            "program {{ budget(4); buffer packet[1,4] {{ scope {{
                spawn first(x = move(packet)) {{ return x[0]; }}
                {access}
            }} }} else {{}} }}"
        );
        let err = gilt::runtime::emit(&source).unwrap_err();
        assert_eq!(err.start, source.rfind("packet").unwrap(), "{err:?}");
        assert_eq!(&source[err.start..err.end], "packet");
        let site = source.find("packet)").unwrap();
        assert!(
            err.message
                .contains(&format!("`packet` moved at byte {site}")),
            "{err:?}"
        );
    }
}

#[test]
fn early_return_drains_children_before_releasing_parent_buffers() {
    let body = "import std.v1.output;
        fn ready() { output.write(1); }
        budget(8);
        buffer packet[1,8] {
            packet[0] = 42;
            scope {
                spawn pending(x = packet[0]) { print(x); return x; }
                ready();
                return;
            }
        } else { assert(0); }
        print(9);";
    let result = run(body);
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"142\n");
    let c = gilt::runtime::emit(&format!("program {{ {body} }}")).unwrap();
    let main = c.split_once("int main(").unwrap().1;
    assert!(main.find("drain_tasks();").unwrap() < main.find("free(v_packet);").unwrap());
}

#[test]
fn deadline_scopes_reject_unbounded_output_at_the_call() {
    for (body, call) in [
        ("print(1);", "print"),
        ("emit(65);", "emit"),
        ("hex(1);", "hex"),
        ("scope { indirect(); }", "indirect"),
        ("spawn h(x = 1) { output.write(x); return x; }", "output"),
    ] {
        let source = format!(
            "program {{ import std.v1.clock; import std.v1.output;
             fn send() {{ output.print(1); }}
             fn indirect() {{ send(); }}
             let end = clock.deadline_ns(10);
             scope(end) {{ {body} }} }}"
        );
        let error = gilt::runtime::emit(&source).unwrap_err();
        assert_eq!(&source[error.start..error.end], call);
        assert!(error.message.contains("bounded completion"), "{error:?}");
    }
}

#[test]
fn nested_cleanup_restores_outer_handles_and_deadline() {
    let result = run("import std.v1.clock;
        let end = clock.deadline_ns(10000000000);
        scope {
            spawn outer(x = 1) { write(x); return x; }
            scope(end) {
                spawn inner(x = 2) { yield; return x; }
                let value = join(inner);
                assert(value == 2);
            }
            write(3);
            let value = join(outer);
            print(value);
        }");
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"311\n");
    for body in [
        "scope(end) { let value = join(outer); }",
        "scope(end) { cancel(outer); }",
    ] {
        let source = format!(
            "program {{ import std.v1.clock; let end = clock.deadline_ns(10);
            scope {{ spawn outer(x = 1) {{ return x; }} {body} }} }}"
        );
        let error = gilt::runtime::emit(&source).unwrap_err();
        assert_eq!(&source[error.start..error.end], "outer");
    }
    let source = "program { import std.v1.clock; let t = clock.wall_ns(); scope(t) {} }";
    let error = gilt::runtime::emit(source).unwrap_err();
    assert!(error.message.contains("clock.deadline_ns"), "{error:?}");
}

#[test]
fn helper_calls_cannot_introduce_a_nested_task_scope() {
    let source = "program {
        fn nested() { if 1 { scope {} } }
        scope { spawn pending(x = 1) { return x; } nested(); }
    }";
    let error = gilt::runtime::emit(source).unwrap_err();
    assert_eq!(&source[error.start..error.end], "scope");
    assert!(error.message.contains("helper"), "{error:?}");
}

#[test]
fn join_runs_the_child_once_with_its_original_input() {
    let result = run("let n = 40;
         scope {
             spawn answer(x = n) { write(x); return x + 2; }
             n = 1;
             write(n);
             let value = join(answer);
             print(value);
         }");
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"14042\n");
}

#[test]
fn cleanup_drains_unjoined_children_in_creation_order_before_parent_continues() {
    let result = run("let i = 0;
         while i < 2 {
             scope {
                 spawn z(x = i) { write(x); return x; }
                 spawn a(y = i + 2) { write(y); return y; }
                 i = i + 1;
                 if i == 2 { return; }
                 write(9);
             }
             print(i);
         }");
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"9021\n13");
}

#[test]
fn unsupported_task_builds_leave_no_output_directory() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("child.gilt"),
        "program { scope { spawn h(x = 1) { return x; } } }",
    )
    .unwrap();
    let mut cases = vec![(vec!["--verify"], 1, "task scopes")];
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        cases.push((
            vec!["--backend", "direct"],
            2,
            "unsupported runtime statement",
        ));
    }
    for (options, code, reason) in cases {
        let result = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir.path())
            .args(["runtime", "child.gilt"])
            .args(options)
            .args(["--out", "out"])
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(code), "{result:?}");
        let diagnostic = if code == 1 {
            result.stdout
        } else {
            result.stderr
        };
        assert!(String::from_utf8_lossy(&diagnostic).contains(reason));
        assert!(!dir.path().join("out").exists());
    }
}

#[test]
fn task_scopes_require_runtime_checks_and_limit_admission() {
    let child = "spawn h(x = 1) { return x; }";
    let source = format!("program {{ scope {{ {child} }} }}");
    let error = gilt::runtime::verify(&source).unwrap_err();
    assert!(error.message.contains("task scopes"), "{error:?}");
    let children = (0..65)
        .map(|i| format!("spawn h{i}(x = {i}) {{ return x; }}"))
        .collect::<String>();
    let error = gilt::runtime::emit(&format!("program {{ scope {{ {children} }} }}")).unwrap_err();
    assert!(error.message.contains("64 children"), "{error:?}");
}

#[test]
fn failure_cancels_pending_children_and_preserves_the_first_error() {
    for (exit, expected, output, first, second) in [
        (
            "assert(0);",
            "assertion failed",
            "",
            "cancelled",
            "cancelled",
        ),
        (
            "let n = join(other);",
            "underflow",
            "2",
            "cancelled",
            "failed",
        ),
        ("", "division by zero", "1", "failed", "cancelled"),
    ] {
        let result = run(&format!(
            "scope {{
                 spawn bad(x = 0) {{ write(1); return 1 / x; }}
                 spawn other(y = 0) {{ write(2); return y - 1; }}
                 spawn last(z = 3) {{ write(z); return z; }}
                 {exit}
             }}
             print(4);"
        ));
        assert_eq!(result.status.code(), Some(2));
        assert_eq!(result.stdout, output.as_bytes());
        assert_eq!(
            result.stderr,
            format!("gilt: {expected}\ntask 0: {first}\ntask 1: {second}\ntask 2: cancelled\n")
                .as_bytes()
        );
    }
}

#[test]
fn failure_at_yield_keeps_completed_results_and_stops_suspended_siblings() {
    let result = run("scope {
        spawn waiting(x = 1) { write(x); yield; write(9); return x; }
        spawn bad(x = 0) { write(2); return 1 / x; }
        spawn done(x = 3) { write(x); return x; }
        spawn pending(x = 4) { write(x); return x; }
        let value = join(done);
        let next = join(waiting);
    }");
    assert_eq!(result.status.code(), Some(2));
    assert_eq!(result.stdout, b"312");
    assert_eq!(result.stderr, b"gilt: division by zero\ntask 0: cancelled\ntask 1: failed\ntask 2: succeeded\ntask 3: cancelled\n");
}

#[test]
fn cancellation_wins_before_start_but_cannot_replace_a_completed_result() {
    let result = run("scope {
        spawn waiting(x = 1) { write(x); yield; write(3); return x; }
        spawn bad(x = 0) { write(9); return 1 / x; }
        spawn done(x = 2) { write(x); return x + 2; }
        cancel(bad);
        cancel(bad);
        let first = join(waiting);
        cancel(done);
        let value = join(done);
        write(value);
        let missing = join(bad);
    }");
    assert_eq!(result.status.code(), Some(2));
    assert_eq!(result.stdout, b"1234");
    assert_eq!(
        result.stderr,
        b"gilt: task cancelled\ntask 0: succeeded\ntask 1: cancelled\ntask 2: succeeded\n"
    );
}

#[test]
fn resumed_child_can_fail_after_its_sibling_succeeds() {
    let result = run("scope {
        spawn bad(x = 0) { yield; assert(x); return x; }
        spawn done(x = 2) { write(x); return x; }
        spawn skipped(x = 3) { write(x); return x; }
        cancel(skipped);
    }");
    assert_eq!(result.status.code(), Some(2));
    assert_eq!(result.stdout, b"2");
    assert_eq!(
        result.stderr,
        b"gilt: assertion failed: assert(x)\ntask 0: failed\ntask 1: succeeded\ntask 2: cancelled\n"
    );
}

#[test]
fn cancel_helper_and_task_cancellation_can_share_a_scope() {
    let result = run("import std.v1.output;
        fn cancel() { output.write(1); }
        scope {
            spawn pending(x = 0) { assert(x); return x; }
            cancel();
            cancel(pending);
        }");
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"1");
    assert!(result.stderr.is_empty());
}

#[test]
fn cleanup_skips_cancelled_children_and_resets_the_scope() {
    let result = run("scope {
        spawn skipped(x = 0) { assert(x); return x; }
        cancel(skipped);
    }
    scope { spawn next(x = 2) { write(x); yield; return x; } }");
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"2");
    assert!(result.stderr.is_empty());
}

#[test]
fn handles_cannot_escape_or_be_consumed_twice() {
    for (tail, expected) in [
        ("saved = h; }", "task handle cannot be used as a scalar"),
        ("let n = join(h); let m = join(h); }", "already joined"),
        ("} let n = join(h);", "handle's task scope"),
        ("if 1 { let n = join(h); } }", "handle's task scope"),
        ("let n = join(h); cancel(h); }", "already joined"),
        ("} cancel(h);", "handle's task scope"),
    ] {
        let source =
            format!("program {{ let saved = 0; scope {{ spawn h(x = 1) {{ return x; }} {tail} }}");
        let error = gilt::runtime::emit(&source).unwrap_err();
        assert!(error.message.contains(expected), "{error:?}");
        assert_eq!(&source[error.start..error.end], "h");
    }
}

#[test]
fn task_scopes_keep_native_regex_support() {
    let result = run("scope { spawn h(x = 1) { return x; } } matching(1,2) { print(1); }");
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"1\n");
}
