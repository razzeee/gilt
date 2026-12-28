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
fn failure_drains_remaining_children_once_and_preserves_the_first_error() {
    for (exit, expected) in [
        ("assert(0);", "assertion failed"),
        ("let n = join(bad);", "division by zero"),
        ("", "division by zero"),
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
        assert_eq!(result.stdout, b"123");
        assert_eq!(result.stderr, format!("gilt: {expected}\n").as_bytes());
    }
}

#[test]
fn handles_cannot_escape_or_be_consumed_twice() {
    for (tail, expected) in [
        ("saved = h; }", "task handle cannot be used as a scalar"),
        ("let n = join(h); let m = join(h); }", "already joined"),
        ("} let n = join(h);", "handle's task scope"),
        ("if 1 { let n = join(h); } }", "handle's task scope"),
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
