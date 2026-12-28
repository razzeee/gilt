use std::{fs, process::Command};

fn build(body: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("app.gilt"), format!("program {{ {body} }}")).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir.path())
        .args(["runtime", "app.gilt", "--out", "out"])
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    dir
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
fn bounded_buffer_requires_a_budget_and_a_scoped_owner() {
    for body in [
        "buffer a[0,0] {} else {}",
        "budget(0); budget(1);",
        "if 1 { budget(1); }",
        "budget(1); buffer a[1,1] {}",
        "budget(1); buffer a[1,1] { let b = a; } else {}",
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
    fs::write(
        dir.path().join("app.proof"),
        "program { budget(0); buffer a[0,0] {} else {} }",
    )
    .unwrap();
    for (flags, message) in [
        (vec!["--verify"], "dynamic buffer allocation"),
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        (vec!["--backend", "direct"], "unsupported runtime statement"),
    ] {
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
    fs::write(
        dir.path().join("counts.c"),
        r#"#include <stdio.h>
#include <stdlib.h>
void *__real_calloc(size_t,size_t);
void __real_free(void *);
static unsigned attempts, allocations, releases;
void *__wrap_calloc(size_t n,size_t size) {
    if (++attempts == atoi(getenv("REFUSE"))) return NULL;
    void *p = __real_calloc(n,size);
    if (p) allocations++;
    return p;
}
void __wrap_free(void *p) {
    if (p) releases++;
    __real_free(p);
}
__attribute__((destructor)) static void report(void) {
    fprintf(stderr,"%u %u %u\n",attempts,allocations,releases);
}
"#,
    )
    .unwrap();
    let link = Command::new("gcc")
        .current_dir(dir.path())
        .args([
            "out/program.c",
            "counts.c",
            "-Wl,--wrap=calloc,--wrap=free",
            "-o",
            "counted",
        ])
        .output()
        .unwrap();
    assert!(link.status.success(), "{link:?}");
    for (early, refuse, stdout, counts) in [
        ("0", "0", "full\n0\n", "3 3 3\n"),
        ("1", "0", "full\n", "2 2 2\n"),
        ("0", "1", "failed\n", "1 0 0\n"),
        ("0", "2", "42\n", "2 1 1\n"),
        ("0", "3", "full\nlost budget\n", "3 2 2\n"),
    ] {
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
