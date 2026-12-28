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
        b"gilt: assertion failed\ntask 0: failed\ntask 1: succeeded\ntask 2: cancelled\n"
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
