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
    let dir = tempfile::tempdir().unwrap();
    let c = dir.path().join("channel.c");
    let exe = dir.path().join("channel");
    fs::write(&c, gilt::runtime::emit(&source).unwrap()).unwrap();
    assert!(
        Command::new("gcc")
            .arg("-DGILT_TASK_TRACE=128")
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
    let dir = build(capacity, schedule);
    let exe = dir.path().join("channel");
    let trace = dir.path().join("schedule");
    let result = Command::new(&exe)
        .env("GILT_TASK_RECORD", &trace)
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    let replay = Command::new(exe)
        .env("GILT_TASK_REPLAY", &trace)
        .output()
        .unwrap();
    assert!(replay.status.success(), "{replay:?}");
    assert!(replay.stdout.is_empty());
    result.stdout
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
