use std::{fs, process::Command};

#[test]
fn channels_reject_invalid_bounds_and_duplicate_ownership() {
    for (body, target, reason) in [
        ("channel q[0];", "0", "capacity"),
        ("channel q[65];", "65", "capacity"),
        (
            "channel q[1]; send h(q,move(a)); print(a[0]);",
            "a",
            "moved",
        ),
        (
            "channel q[1]; send h(q,move(a)); cancel(h); let n=join(h,b); let m=join(h,b);",
            "h",
            "already joined",
        ),
        (
            "channel q[1]; spawn h(x=share(b)) { return x[0]; } let n=receive(q,b);",
            "b",
            "shared",
        ),
        (
            "channel q[1]; spawn h(x=share(a)) { return x[0]; } send s(q,move(a));",
            "a",
            "shared",
        ),
        (
            "spawn first(x=share(a)) { return x[0]; }
             spawn second(Some(y)=Some(share(a))) { yield; return y[0]; }
             let done=join(first); a[0]=1;",
            "a",
            "shared",
        ),
        ("channel q[1]; } scope { close(q);", "q", "channel"),
    ] {
        let source = format!(
            "program {{ budget(2); buffer a[1,1] {{ buffer b[1,1] {{
            scope {{ {body} }} }} else {{}} }} else {{}} }}"
        );
        let error = gilt::runtime::emit(&source).unwrap_err();
        assert!(error.message.contains(reason), "{error:?}");
        assert_eq!(&source[error.start..error.end], target, "{error:?}");
    }
}

fn build(capacity: usize, schedule: &str) -> tempfile::TempDir {
    build_with(capacity, schedule, &[])
}

fn build_with(capacity: usize, schedule: &str, limits: &[&str]) -> tempfile::TempDir {
    let source = format!(
        "program {{
            budget(5);
            buffer a[1,1] {{
                buffer b[1,2] {{
                    buffer out[0,0] {{
                        a[0] = 17;
                        b[0] = 93;
                        buffer c[1,1] {{ buffer d[1,1] {{
                            c[0] = 51;
                            d[0] = 74;
                            scope {{
                                channel q[{capacity}];
                                {schedule}
                            }}
                        }} else {{ assert(0); }} }} else {{ assert(0); }}
                    }} else {{ assert(0); }}
                }} else {{ assert(0); }}
            }} else {{ assert(0); }}
            buffer all[5,5] {{ print(len(all)); }} else {{ assert(0); }}
        }}"
    );
    compile(&source, limits)
}

fn compile(source: &str, limits: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let c = dir.path().join("channel.c");
    let exe = dir.path().join("channel");
    fs::write(&c, gilt::runtime::emit(source).unwrap()).unwrap();
    assert!(
        Command::new("gcc")
            .arg("-DGILT_TASK_TRACE=128")
            .args(limits)
            .arg(c)
            .arg("-o")
            .arg(&exe)
            .status()
            .unwrap()
            .success()
    );
    dir
}

fn run(capacity: usize, schedule: &str) -> Vec<u8> {
    replay(&build(capacity, schedule), 0).stdout
}

fn run_workers(dir: &tempfile::TempDir, status: i32) -> std::process::Output {
    let output = Command::new("timeout")
        .arg("3")
        .arg(dir.path().join("channel"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(status), "{output:?}");
    output
}

#[test]
fn native_workers_overlap_independent_nested_transfers_and_restore_the_budget() {
    let source = "program {
        budget(3);
        buffer a[1,1] { buffer b[1,1] { buffer c[1,1] {
            scope {
                spawn left(Pair { first: x, second: Some(y) } =
                           Pair { first: move(a), second: Some(move(b)) }) {
                    x[0] = 3; y[0] = 4; write(x[0]); return x[0] + y[0];
                }
                spawn right(z=move(c)) { z[0] = 8; write(z[0]); return z[0]; }
                spawn third(p=4) { write(p); return p; }
                spawn fourth(q=5) { write(q); return q; }
                let l = join(left); let r = join(right);
                let t = join(third); let f = join(fourth); print(l + r);
            }
        } else { assert(0); } } else { assert(0); } } else { assert(0); }
        buffer all[3,3] { print(10 + len(all)); } else { assert(0); }
    }";
    let dir = tempfile::tempdir().unwrap();
    let c = dir.path().join("workers.c");
    let exe = dir.path().join("workers");
    let probe = r#"
#include <pthread.h>
#include <stdatomic.h>
#include <stdarg.h>
static pthread_barrier_t gate;
static void setup(void) { pthread_barrier_init(&gate,NULL,GILT_TASK_WORKERS); }
int __wrap_fprintf(FILE *sink,const char *format,...) {
    static pthread_once_t once=PTHREAD_ONCE_INIT;
    if(sink!=stdout) abort();
    pthread_once(&once,setup);
    va_list args;
    va_start(args,format);
    unsigned long long value=va_arg(args,unsigned long long);
    va_end(args);
    if(value<10) {
        static _Thread_local int seen;
        static atomic_int threads;
        if(!seen && atomic_fetch_add(&threads,1)>=GILT_TASK_WORKERS) abort();
        seen=1;
        pthread_barrier_wait(&gate);
        int result=printf(format,value);
        pthread_barrier_wait(&gate);
        return result;
    }
    return printf(format,value);
}
"#;
    fs::write(&c, gilt::runtime::emit(source).unwrap() + probe).unwrap();
    for workers in [1, 2] {
        assert!(
            Command::new("gcc")
                .args(["-pthread", "-Wl,--wrap=fprintf"])
                .arg(format!("-DGILT_TASK_WORKERS={workers}"))
                .arg(&c)
                .arg("-o")
                .arg(&exe)
                .status()
                .unwrap()
                .success()
        );
        let output = Command::new("timeout").arg("3").arg(&exe).output().unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(matches!(&output.stdout[..2], b"38" | b"83"));
        assert!(matches!(&output.stdout[2..4], b"45" | b"54"));
        assert_eq!(&output.stdout[4..], b"15\n13\n");
    }
}

#[test]
fn saturated_senders_park_before_the_parent_receives_or_drains() {
    let source = "program {
        budget(3);
        buffer a[1,1] { buffer b[1,1] { buffer c[1,1] { buffer out[0,0] {
            a[0]=17; b[0]=93; c[0]=51;
            scope {
                channel q[1];
                send first(q,move(a)); send second(q,move(b)); send third(q,move(c));
                let accepted=receive(q,out); assert(accepted==1); print(out[0]);
                let next=receive(q,out); assert(next==1); print(out[0]);
                let last=poll(third); assert(last==1);
            }
        } else {} } else {} } else {} } else {}
        buffer all[3,3] { print(len(all)); } else { assert(0); }
    }";
    let probe = r#"
#include <assert.h>
#include <stdatomic.h>
static pthread_barrier_t senders;
static atomic_int arrivals;
__attribute__((constructor)) static void setup(void) {
    assert(!pthread_barrier_init(&senders,NULL,2));
}
int __real_pthread_mutex_lock(pthread_mutex_t *);
int __wrap_pthread_mutex_lock(pthread_mutex_t *mutex) {
    static _Thread_local int seen;
    if(pool && active_task && active_task->channel && !seen) {
        seen=1;
        atomic_fetch_add(&arrivals,1);
        pthread_barrier_wait(&senders);
    }
    return __real_pthread_mutex_lock(mutex);
}
__attribute__((destructor)) static void check(void) { assert(arrivals==2); }
"#;
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.c"),
        gilt::runtime::emit(source).unwrap() + probe,
    )
    .unwrap();
    assert!(
        Command::new("gcc")
            .current_dir(dir.path())
            .args([
                "app.c",
                "-DGILT_TASK_WORKERS=2",
                "-DGILT_TASK_QUEUE=2",
                "-pthread",
                "-Wl,--wrap=pthread_mutex_lock"
            ])
            .status()
            .unwrap()
            .success()
    );
    let result = Command::new("timeout")
        .current_dir(dir.path())
        .args(["3", "./a.out"])
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"17\n93\n3\n");
}

#[test]
fn native_workers_leave_room_for_receive_and_cleanup_at_queue_capacity() {
    for workers in ["-DGILT_TASK_WORKERS=1", "-DGILT_TASK_WORKERS=2"] {
        let dir = build_with(
            1,
            "send first(q,move(a)); send second(q,move(b)); send third(q,move(c));
             spawn reader(x=share(d)) { yield; return x[0]; }
             spawn other(y=share(d)) { yield; return y[0]; }
             let left = join(reader); let right = join(other); print(left + right);
             let queued = poll(second); assert(queued == 0);
             let behind = poll(third); assert(behind == 0);
             spawn check_left(n=left) { assert(n == 74); return n; }
             spawn check_right(m=right) { assert(m == 74); return m; }
             let value = receive(q,out); assert(value == 1); print(out[0]);
             let accepted = poll(second); print(accepted);
             let waiting = poll(third); print(waiting);
             let next = receive(q,out); assert(next == 1); print(out[0]);
             let awake = poll(third); assert(awake == 1);
             close(q);
             let last = receive(q,out); assert(last == 1); print(out[0]);
             let end = receive(q,out); assert(end == 2);
             d[0] = 1;",
            &[
                workers,
                "-pthread",
                "-DGILT_TASK_QUEUE=4",
                "-DGILT_TASK_LIMIT=4",
            ],
        );
        let output = run_workers(&dir, 0);
        assert_eq!(output.stdout, b"148\n17\n1\n0\n93\n51\n5\n");
        assert_eq!(replay(&dir, 0).stdout, output.stdout);
    }
}

#[test]
fn native_workers_release_every_transfer_before_reporting_one_failure() {
    let dir = build_with(
        1,
        "send first(q,move(a)); send second(q,move(b));
         spawn left(x=move(c)) { write(x[0]); return x[0]; }
         spawn right(y=move(d)) { write(y[0]); return y[0]; }",
        &[
            "-pthread",
            "-DGILT_TASK_WORKERS=2",
            "-DGILT_TASK_LIMIT=3",
            "-DGILT_TASK_QUEUE=3",
            "-DGILT_TASK_BYTES=5",
            "tests/fixtures/worker_failures.c",
            "-Wl,--wrap=fprintf,--wrap=free",
        ],
    );
    let output = run_workers(&dir, 2);
    assert!(output.stdout.is_empty());
    let outcomes = output
        .stderr
        .strip_prefix(b"gilt: write failed\ntask 0: succeeded\ntask 1: cancelled\n")
        .unwrap();
    assert!(matches!(
        outcomes,
        b"task 2: failed\ntask 3: cancelled\n" | b"task 2: cancelled\ntask 3: failed\n"
    ));
}

#[test]
fn native_workers_report_only_the_failed_access_and_its_inputs() {
    check_worker_access(
        ("x[arg(3)+arg(1)]", "5 length=1 arg(1)=2 arg(3)=3"),
        ("y[arg(2)]", "7 length=1 arg(2)=7"),
        None,
        &["2", "7", "3"],
    );
}

#[test]
fn native_workers_release_nested_inputs_and_transfer_only_the_failed_index() {
    check_worker_access(
        (
            "x[arg(3)+arg(1)+arg(4)]",
            "9 length=1 arg(1)=2 arg(3)=3 arg(4)=4",
        ),
        (
            "y[arg(5)+arg(2)+arg(6)]",
            "18 length=1 arg(2)=7 arg(5)=5 arg(6)=6",
        ),
        Some("arg(7)+arg(8)+arg(9)"),
        &["2", "7", "3", "4", "5", "6", "1", "1", "1"],
    );
}

fn check_worker_access(
    left: (&str, &str),
    right: (&str, &str),
    outer: Option<&str>,
    args: &[&str],
) {
    let mut flags = vec![
        "-pthread",
        "-DGILT_TASK_WORKERS=2",
        "-DGILT_TEST_INDEX_FAILURE",
        "tests/fixtures/worker_failures.c",
        "-Wl,--wrap=fprintf,--wrap=free",
    ];
    let (x, y) = if let Some(outer) = outer {
        flags.extend(["-DGILT_TEST_NESTED_INPUTS", "-Wl,--wrap=realloc"]);
        (
            format!("x[{outer} && {}]", left.0),
            format!("y[{outer} && {}]", right.0),
        )
    } else {
        (left.0.to_owned(), right.0.to_owned())
    };
    let source = format!(
        "program {{
        budget(4);
        buffer a[1,1] {{ buffer b[1,1] {{ buffer c[1,1] {{ buffer d[1,1] {{
            a[0]=17; b[0]=93; c[0]=51; d[0]=74;
            scope {{
                channel q[1]; send first(q,move(a)); send second(q,move(b));
                spawn left(x=move(c)) {{ write(x[0]); return {x}; }}
                spawn right(y=move(d)) {{ write(y[0]); return {y}; }}
            }}
        }} else {{}} }} else {{}} }} else {{}} }} else {{}}
    }}"
    );
    let dir = compile(&source, &flags);
    let output = Command::new("timeout")
        .arg("3")
        .arg(dir.path().join("channel"))
        .args(args)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    let (access, details, left, right) = if stderr.ends_with("task 2: failed\ntask 3: cancelled\n")
    {
        (left.0, left.1, "failed", "cancelled")
    } else {
        (right.0, right.1, "cancelled", "failed")
    };
    let start = source.find(access).unwrap();
    let end = start + access.len();
    let name = &access[..1];
    assert_eq!(
        stderr,
        format!(
            "gilt: index out of range at bytes {start}..{end}: `{name}` index={details}\n\
             task 0: succeeded\ntask 1: cancelled\ntask 2: {left}\ntask 3: {right}\n"
        )
    );
}

#[test]
fn native_workers_expire_both_children_at_the_earliest_nested_deadline() {
    for (outer, inner, outcome) in [(20, 10, "cancelled"), (10, 20, "expired")] {
        let dir = compile(
            &format!(
                "program {{
                    import std.v1.clock;
                    let parent = clock.deadline_ns({outer});
                    let child = clock.deadline_ns({inner});
                    scope(parent) {{
                        spawn pending(x=0) {{ assert(x); return x; }}
                        scope(child) {{
                            spawn left(x=1) {{ yield; assert(0); return x; }}
                            spawn right(y=2) {{ yield; assert(0); return y; }}
                        }}
                    }}
                }}"
            ),
            &[
                "-pthread",
                "-DGILT_TASK_WORKERS=2",
                "-DGILT_TASK_DEPTH=2",
                "-DGILT_TASK_LIMIT=3",
                "-DGILT_TASK_QUEUE=3",
                "tests/fixtures/worker_clock.c",
                "-Wl,--wrap=pthread_create,--wrap=clock_gettime",
            ],
        );
        let output = run_workers(&dir, 2);
        assert!(output.stdout.is_empty());
        assert_eq!(
            output.stderr,
            format!(
                "gilt: deadline expired\ntask 0: {outcome}\ntask 1: expired\ntask 2: expired\n"
            )
            .as_bytes()
        );
    }
}

fn replay(dir: &tempfile::TempDir, status: i32) -> std::process::Output {
    let exe = dir.path().join("channel");
    let trace = dir.path().join("schedule");
    let result = Command::new(&exe)
        .env("GILT_TASK_RECORD", &trace)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(status), "{result:?}");
    let replay = Command::new(exe)
        .env("GILT_TASK_REPLAY", &trace)
        .output()
        .unwrap();
    assert_eq!(replay.status.code(), Some(status), "{replay:?}");
    assert_eq!(replay.stderr, result.stderr);
    assert!(replay.stdout.is_empty());
    result
}

#[test]
fn saturated_scope_can_cancel_receive_and_drain_without_admitting_more_work() {
    let dir = build_with(
        1,
        "send first(q,move(a)); send waiting(q,move(b));
         spawn child(x=move(c)) { print(x[0]); return x[0]; }
         send refused(q,move(d)); cancel(refused);
         let failed = join(refused,out); print(failed); print(out[0]);
         cancel(waiting);
         let cancelled = join(waiting,out); print(cancelled); print(out[0]);
         let value = receive(q,out); print(value); print(out[0]);",
        &[
            "-DGILT_TASK_LIMIT=2",
            "-DGILT_TASK_QUEUE=2",
            "-DGILT_TASK_BYTES=4",
        ],
    );
    assert_eq!(replay(&dir, 0).stdout, b"4\n74\n3\n93\n1\n17\n51\n5\n");
}

#[test]
fn batches_run_waiting_children_in_order_and_explicit_yield_resets_the_batch() {
    let dir = build_with(
        1,
        "spawn long(x=1) { write(x); yield; write(3); write(4); write(6); return x; }
         spawn first(y=2) { write(y); return y; }
         spawn second(z=5) { write(z); return z; }
         let done = join(long); print(done);",
        &["-DGILT_TASK_BATCH=2", "-DGILT_TASK_QUEUE=3"],
    );
    assert_eq!(replay(&dir, 0).stdout, b"1234561\n5\n");
}

#[test]
fn batch_expression_lets_each_long_sibling_start_before_the_previous_one_finishes() {
    let dir = build_with(
        1,
        "spawn first(x=1) { write(x); write(2); write(9); return x; }
         spawn second(y=3) { write(y); write(4); write(8); return y; }
         spawn third(z=5) { write(z); write(6); write(7); return z; }",
        &["-DGILT_TASK_BATCH=1+1"],
    );
    assert_eq!(replay(&dir, 0).stdout, b"1234567895\n");
}

#[test]
fn zero_byte_limit_allows_empty_sends_and_shared_inputs_but_returns_owned_bytes() {
    let dir = build_with(
        1,
        "send empty(q,move(out)); let accepted = poll(empty); print(accepted);
         send refused(q,move(a)); let status = join(refused,c); print(status); print(c[0]);
         spawn reader(x=share(b)) { print(x[0]); return x[0]; }",
        &["-DGILT_TASK_BYTES=0"],
    );
    assert_eq!(replay(&dir, 0).stdout, b"1\n4\n17\n93\n5\n");
}

#[test]
fn nested_scopes_share_live_queue_and_byte_limits() {
    for (limit, reason) in [
        ("-DGILT_TASK_LIMIT=0|1", "live task"),
        ("-DGILT_TASK_QUEUE=0|1", "task queue"),
        ("-DGILT_TASK_BYTES=1", "task byte"),
    ] {
        let dir = compile(
            "program { import std.v1.clock;
                let end = clock.deadline_ns(10000000000);
                budget(2);
                buffer a[1,1] { buffer b[1,1] {
                    scope(end) {
                        spawn outer(x=move(a)) { return x[0]; }
                        scope { spawn inner(y=move(b)) { return y[0]; } }
                    }
                } else { assert(0); } } else { assert(0); }
            }",
            &[limit],
        );
        let result = replay(&dir, 2);
        assert_eq!(
            result.stderr,
            format!("gilt: {reason} limit exceeded\ntask 0: cancelled\n").as_bytes()
        );
    }
}

#[test]
fn buffered_byte_limit_charges_capacity_and_reuses_space_after_receive() {
    let dir = build_with(
        1,
        "send first(q,move(a)); send refused(q,move(b));
         let decision = poll(refused); print(decision);
         let status = join(refused,out); print(status); print(out[0]);
         send second(q,move(c)); let pending = poll(second); print(pending);
         let value = receive(q,out); print(out[0]);
         send last(q,move(d)); let next = poll(last); print(next);
         let item = receive(q,out); print(out[0]);
         let final_item = receive(q,out); print(out[0]);",
        &["-DGILT_TASK_BYTES=2"],
    );
    assert_eq!(replay(&dir, 0).stdout, b"4\n4\n93\n0\n17\n0\n51\n74\n5\n");
}

#[test]
fn buffered_byte_limit_combines_waiters_and_owned_task_inputs() {
    let dir = build_with(
        1,
        "send first(q,move(a)); send waiting(q,move(b));
         spawn extra(Pair { left: x, right: y } = Pair { left: move(c), right: move(d) }) {
             return x[0] + y[0];
         }",
        &["-DGILT_TASK_BYTES=4"],
    );
    assert_eq!(
        replay(&dir, 2).stderr,
        b"gilt: task byte limit exceeded\ntask 0: succeeded\ntask 1: cancelled\n"
    );
}

#[test]
fn queue_limit_includes_waiting_senders_and_still_allows_receive_and_cleanup() {
    let dir = build_with(
        1,
        "send first(q,move(a)); send waiting(q,move(b));
         send refused(q,move(c)); let decision = poll(refused); assert(decision == 4);
         let status = join(refused,out);
         print(status); print(out[0]);
         let value = receive(q,out); print(out[0]);
         let ready = poll(waiting); print(ready);
         send last(q,move(d)); let pending = poll(last); print(pending);",
        &["-DGILT_TASK_QUEUE=1"],
    );
    assert_eq!(replay(&dir, 0).stdout, b"4\n51\n17\n1\n0\n5\n");
}

#[test]
fn queue_limit_refuses_a_child_while_a_sender_waits() {
    let dir = build_with(
        1,
        "send first(q,move(a)); send waiting(q,move(b));
         spawn extra(x=1) { print(x); return x; }",
        &["-DGILT_TASK_QUEUE=1"],
    );
    let result = replay(&dir, 2);
    assert!(result.stdout.is_empty());
    assert_eq!(
        result.stderr,
        b"gilt: task queue limit exceeded\ntask 0: succeeded\ntask 1: cancelled\n"
    );
}

#[test]
fn depth_limit_counts_nested_scopes_and_resets_after_drain() {
    let dir = compile(
        "program { import std.v1.clock;
            let end = clock.deadline_ns(10000000000);
            scope { scope(end) {} }
            scope { print(1); scope(end) { scope {} } }
        }",
        &["-DGILT_TASK_DEPTH=2"],
    );
    let result = replay(&dir, 2);
    assert_eq!(result.stdout, b"1\n");
    assert_eq!(result.stderr, b"gilt: task depth limit exceeded\n");
}

#[test]
fn live_task_limit_releases_completed_children_and_refuses_excess_work() {
    let dir = build_with(
        1,
        "spawn first(x=1) { print(x); return x; }
         let done = join(first);
         spawn second(y=2) { print(y); return y; }
         spawn third(z=3) { print(z); return z; }",
        &["-DGILT_TASK_LIMIT=1"],
    );
    let result = replay(&dir, 2);
    assert_eq!(result.stdout, b"1\n");
    assert_eq!(
        result.stderr,
        b"gilt: live task limit exceeded\ntask 0: succeeded\ntask 1: cancelled\n"
    );
}

#[test]
fn replay_detects_changes_to_send_admission_and_batch_boundaries() {
    let schedule = "send first(q,move(a));
                    spawn child(x=1) { assert(x); assert(x); return x; }";
    let dir = build(1, schedule);
    assert_eq!(replay(&dir, 0).stdout, b"5\n");
    for (limit, event) in [
        ("-DGILT_TASK_BYTES=0", "3: expected sent 0, got withdrawn 0"),
        (
            "-DGILT_TASK_BATCH=1",
            "7: expected succeeded 1, got yield 1",
        ),
    ] {
        let changed = build_with(1, schedule, &[limit]);
        let result = Command::new(changed.path().join("channel"))
            .env("GILT_TASK_REPLAY", dir.path().join("schedule"))
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(3), "{result:?}");
        assert!(result.stdout.is_empty());
        assert_eq!(
            result.stderr,
            format!("gilt: task trace diverged at event {event}\n").as_bytes()
        );
    }
}

#[test]
fn replay_detects_an_omitted_close_without_waiters() {
    let dir = build(1, "channel other[1]; close(other);");
    let trace = dir.path().join("schedule");
    let recorded = Command::new(dir.path().join("channel"))
        .env("GILT_TASK_RECORD", &trace)
        .output()
        .unwrap();
    assert!(recorded.status.success(), "{recorded:?}");
    for (schedule, actual) in [
        ("channel other[1];", "number"),
        ("channel other[1]; close(q);", "close 0"),
    ] {
        let changed = build(1, schedule);
        let replay = Command::new(changed.path().join("channel"))
            .env("GILT_TASK_REPLAY", &trace)
            .output()
            .unwrap();
        assert_eq!(replay.status.code(), Some(3), "{replay:?}");
        assert_eq!(
            replay.stderr,
            format!("gilt: task trace diverged at event 1: expected close 1, got {actual}\n")
                .as_bytes()
        );
    }
}

#[test]
fn close_drains_multiple_accepted_values_in_send_order() {
    let stdout = run(
        2,
        "send first(q,move(a)); send second(q,move(b));
        close(q); close(q);
        let one = receive(q,out); print(one); print(out[0]);
        let two = receive(q,out); print(two); print(out[0]);
        let end = receive(q,out); print(end);",
    );
    assert_eq!(stdout, b"1\n17\n1\n93\n2\n5\n");
}

#[test]
fn receive_wakes_the_waiting_sender_before_close() {
    let stdout = run(
        1,
        "let empty = receive(q,out); print(empty);
         send first(q,move(a));
         send second(q,move(b));
         let waiting = poll(second); print(waiting);
         let one = receive(q,out); print(one); print(out[0]);
         let awake = poll(second); print(awake);
         close(q);
         let two = receive(q,out); print(two); print(out[0]);
         let end = receive(q,out); print(end); print(out[0]);",
    );
    assert_eq!(stdout, b"0\n0\n1\n17\n1\n1\n93\n2\n93\n5\n");
}

#[test]
fn receive_skips_cancelled_senders_and_accepts_only_the_oldest_waiter() {
    let stdout = run(
        1,
        "send first(q,move(a)); send second(q,move(b));
         send third(q,move(c)); send fourth(q,move(d));
         let pending = poll(second); assert(pending == 0);
         let next = poll(third); assert(next == 0);
         let last = poll(fourth); assert(last == 0);
         cancel(second);
         let one = receive(q,out);
         cancel(third);
         assert(one == 1); print(out[0]);
         let accepted = join(third,out); assert(accepted == 1); print(out[0]);
         let waiting = poll(fourth); assert(waiting == 0);
         let rejected = join(second,out); assert(rejected == 3); print(out[0]);
         let two = receive(q,out); assert(two == 1); print(out[0]);
         let awake = poll(fourth); assert(awake == 1);
         close(q);
         let three = receive(q,out); assert(three == 1); print(out[0]);
         let end = receive(q,out); assert(end == 2);",
    );
    assert_eq!(stdout, b"17\n17\n93\n51\n74\n5\n");
}

#[test]
fn first_decision_wins_and_only_rejected_sends_return_the_owner() {
    for (before, after, status) in [
        ("", "cancel(second); close(q);", 3),
        ("", "close(q); cancel(second);", 2),
        ("close(q);", "cancel(second);", 2),
        ("", "", 4),
    ] {
        let stdout = run(
            1,
            &format!(
                "send first(q,move(a));
             {before}
             send second(q,move(b));
             {after}
             let rejected = join(second,out);
             print(rejected); print(len(out)); print(capacity(out)); print(out[0]);
             out[0] = 45;
             cancel(first);
             let accepted = join(first,out); print(accepted); print(out[0]);
             let item = receive(q,out); print(item); print(out[0]);
             close(q);
             let end = receive(q,out); print(end);"
            ),
        );
        assert_eq!(
            stdout,
            format!("{status}\n1\n2\n93\n1\n45\n1\n17\n2\n5\n").as_bytes()
        );
    }
}
