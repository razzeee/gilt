use gilt::engine::{self, Env, Value};
use std::{fs, process::Command};

fn scripted(body: &str) -> std::process::Output {
    let source = format!("program {{ import std.v1.clock; import std.v1.output; {body} }}");
    let program = gilt::runtime::compile(&source, false, None).unwrap();
    assert_eq!(program.imports, ["std.v1.clock", "std.v1.output"]);
    assert_eq!(program.required_services, ["clock", "stdout"]);
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.c"), program.code).unwrap();
    fs::write(
        dir.path().join("clock.c"),
        r#"#include <time.h>
int scripted_time(clockid_t id, struct timespec *out) {
    static int wall, tick;
    static const struct timespec dates[]={{20,42},{10,1}};
    static const struct timespec ticks[]={{1,999999999},{2,0},{2,2},{2,3}};
    if(id==CLOCK_REALTIME && wall<2) *out=dates[wall++];
    else if(id==CLOCK_MONOTONIC && tick<4) *out=ticks[tick++];
    else return -1;
    return 0;
}"#,
    )
    .unwrap();
    assert!(
        Command::new("gcc")
            .current_dir(dir.path())
            .args([
                "app.c",
                "clock.c",
                "-Dclock_gettime=scripted_time",
                "-o",
                "app"
            ])
            .status()
            .unwrap()
            .success()
    );
    Command::new(dir.path().join("app")).output().unwrap()
}

#[test]
fn logical_time_is_an_explicit_policy_input() {
    let result = scripted(
        "let wall = clock.wall_ns(); output.print(wall);
        let tick = clock.monotonic_ns(); output.print(tick);",
    );
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"20000000042\n1999999999\n");
    let logical: u64 = std::str::from_utf8(&result.stdout)
        .unwrap()
        .lines()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let mut policy =
        gilt::syntax::parse("fn fresh(now: u64) -> bool { now < 20000000043 }").unwrap();
    engine::typecheck(&mut policy).unwrap();
    for (now, expected) in [(logical, true), (20000000043, false)] {
        let mut env = Env::from([("now".into(), Value::Number(now.into()))]);
        assert_eq!(
            engine::execute(&policy.functions[0], &mut env, &policy).unwrap(),
            Value::Bool(expected)
        );
    }
}

#[test]
fn one_deadline_survives_wall_rollback_and_expires_at_equality() {
    let result = scripted(
        "let before = clock.wall_ns();
        let end = clock.deadline_ns(3);
        let first = clock.remaining_ns(end);
        let after = clock.wall_ns();
        let exact = clock.remaining_ns(end);
        let late = clock.remaining_ns(end);
        output.print(before); output.print(first); output.print(after);
        output.print(exact); output.print(late);",
    );
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"20000000042\n2\n10000000001\n0\n0\n");
}

#[test]
fn overflowing_deadline_stops_before_output() {
    let result = scripted(
        "let end = clock.deadline_ns(18446744071709551617);
        output.print(1);",
    );
    assert_eq!(result.status.code(), Some(2));
    assert_eq!(result.stderr, b"gilt: deadline overflow\n");
    assert!(result.stdout.is_empty());
}

#[test]
fn largest_representable_deadline_and_zero_duration_are_valid() {
    let result = scripted(
        "let end = clock.deadline_ns(18446744071709551616);
        let left = clock.remaining_ns(end);
        let immediate = clock.deadline_ns(0);
        let expired = clock.remaining_ns(immediate);
        output.print(left); output.print(expired);",
    );
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"18446744071709551615\n0\n");
}

#[test]
fn clock_access_is_explicit_and_deadlines_are_opaque() {
    for (body, expected) in [
        ("let t = clock.wall_ns();", "import std.v1.clock;"),
        (
            "import std.v1.clock; assert(clock.wall_ns());",
            "pure expression",
        ),
        (
            "import std.v1.clock; let t = clock.wall_ns(); let left = clock.remaining_ns(t);",
            "expected a deadline",
        ),
        (
            "import std.v1.clock; let end = clock.deadline_ns(1); end = 2;",
            "clock.remaining_ns",
        ),
        (
            "import std.v1.clock; if 1 { let end = clock.deadline_ns(1); } let left = clock.remaining_ns(end);",
            "expected a deadline",
        ),
    ] {
        let error = gilt::runtime::emit(&format!("program {{ {body} }}")).unwrap_err();
        assert!(error.message.contains(expected), "{error:?}");
    }
    let source = "program { import std.v1.clock; let t = clock.wall_ns(); assert(t); }";
    assert!(
        gilt::runtime::direct_runtime(source)
            .unwrap_err()
            .contains("std.v1.clock")
    );
    assert_eq!(
        gilt::runtime::verify(source).unwrap_err().code,
        "runtime-proof"
    );
    let policy = gilt::examples("fn now() -> u64 { clock.wall_ns() }");
    assert_eq!(policy.status, "failed");
    let unused = gilt::runtime::compile("program { import std.v1.clock; }", false, None).unwrap();
    assert!(unused.required_services.is_empty());
}
