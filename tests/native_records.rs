#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::{fs, path::Path, process::Command};

fn run(dir: &Path, tool: &str, args: &[&str]) {
    let output = Command::new(tool)
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{tool} {args:?}: {output:?}");
}

fn consume(source: &str, host: &str) -> serde_json::Value {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(dir.join("app.gilt"), source).unwrap();
    run(
        dir,
        env!("CARGO_BIN_EXE_gilt"),
        &["runtime", "app.gilt", "--emit", "sharedlib", "--out", "lib"],
    );
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.join("lib/build.json")).unwrap()).unwrap();
    assert_eq!(report["evidence_kind"], "runtime-checks-only");
    assert!(report["source_proof"].is_null());
    assert_eq!(report["executables_validated"], false);
    let lib = &report["artifacts"][0];
    assert_eq!(lib["path"], "libprogram.so");
    assert_eq!(lib["abi"], "x86_64-linux-sysv-gilt-v2");
    assert_eq!(lib["sha256"].as_str().unwrap().len(), 64);
    assert_eq!(lib["translation_validation"], "not-run");
    assert_eq!(lib["execution"], "not-run");
    fs::write(dir.join("host.c"), host).unwrap();
    run(
        dir,
        "gcc",
        &[
            "-std=c11",
            "-Wall",
            "-Werror",
            "host.c",
            "-Llib",
            "-lprogram",
            "-Wl,-rpath,$ORIGIN/lib",
            "-o",
            "host",
        ],
    );
    run(dir, "./host", &[]);
    report
}

#[test]
#[ignore = "requires GCC"]
fn checked_operations_leave_the_callers_buffer_intact_on_failure() {
    consume(
        include_str!("../examples/inventory_item.gilt"),
        r#"
#include "lib/program.h"
#include <assert.h>
_Static_assert(GILT_V2_INPUT_WORDS_restock == 2, "input size");
_Static_assert(GILT_V2_OUTPUT_WORDS_restock == 2, "output size");
int main(void) {
    uint64_t item[] = {UINT64_MAX, 255};
    assert(gilt_v2_restock(item,2,item,2) == GILT_V2_CHECK_FAILED);
    assert(item[0] == UINT64_MAX && item[1] == 255);
    item[1] = 254;
    assert(!gilt_v2_restock(item,2,item,2));
    assert(item[0] == UINT64_MAX && item[1] == 255);
}
"#,
    );
}

#[test]
fn unsupported_inputs_never_publish() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    for (source, flags, expected) in [
        (
            "fn f(x:u8)->u8 { x }",
            &["--verify"][..],
            "without --verify",
        ),
        (
            "fn f(x:u8)->u8 { x }",
            &["--backend", "direct"],
            "C backend",
        ),
        (
            "record Empty {} fn f(x:Empty)->Empty { x }",
            &[],
            "1 to 1024",
        ),
        (
            "fn f(x:u8)->u8 ensures result == 0; { x }",
            &[],
            "contracts",
        ),
        (
            include_str!("../examples/inventory-lookup.gilt"),
            &[],
            "generic function",
        ),
    ] {
        fs::write(dir.join("app.gilt"), source).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args(["runtime", "app.gilt", "--emit", "sharedlib", "--out", "lib"])
            .args(flags)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(expected),
            "{output:?}"
        );
        assert!(!dir.join("lib").exists());
    }
}

#[test]
#[ignore = "requires GCC"]
fn transfer_returns_both_balances_and_acceptance() {
    let report = consume(
        include_str!("../examples/transfer_result.gilt"),
        r#"
#include "lib/program.h"
#include <assert.h>
int main(void) {
    assert(gilt_abi_version() == 2);
    uint64_t in[] = {UINT64_MAX, 0, UINT64_MAX, 1}, out[3];
    assert(!gilt_v2_transfer(in, 4, out, 3));
    assert(out[0] == 0 && out[1] == UINT64_MAX && out[2] == 1);
    in[1] = 1;
    assert(!gilt_v2_transfer(in, 4, out, 3));
    assert(out[0] == UINT64_MAX && out[1] == 1 && out[2] == 0);
    in[3] = 2;
    assert(gilt_v2_transfer(in, 4, out, 3) == GILT_V2_INVALID_ARGUMENT);
    assert(out[0] == UINT64_MAX && out[1] == 1 && out[2] == 0);
    uint64_t old[] = {70, 50, 1};
    assert(!gilt_v2_preserves_original(old, 3, out, 1) && out[0] == 1);
}
"#,
    );
    assert!(
        report["artifacts"][0]["entry_points"]
            .as_array()
            .unwrap()
            .contains(
                &serde_json::json!({"symbol":"gilt_v2_transfer","input_words":4,"output_words":3})
            )
    );
}

#[test]
#[ignore = "requires GCC"]
fn nested_inventory_validates_tags_padding_and_widths_before_writing() {
    consume(
        "
record Item { sku: u64, count: u8 }
enum Failure { Missing, Full(Item), Locked(bool) }
record Reply { outcome: Option<Result<Item, Failure>> }
fn wrap(x: Result<Item, Failure>) -> Reply { Reply { outcome: Some(x) } }
fn count(r: Reply) -> u8 {
    match r.outcome {
        None => 0,
        Some(x) => match x {
            Ok(item) => item.count,
            Err(e) => match e { Locked(flag) => 1, Full(old) => old.count, Missing => 0 }
        }
    }
}
",
        r#"
#include "lib/program.h"
#include <assert.h>
#include <string.h>
int main(void) {
    uint64_t out[5], count;
    uint64_t ok[] = {0,UINT64_MAX,255,0}, success[] = {1,0,UINT64_MAX,255,0};
    assert(!gilt_v2_wrap(ok,4,out,5) && !memcmp(out,success,sizeof out));
    assert(!gilt_v2_count(out,5,&count,1) && count == 255);
    uint64_t full[] = {1,1,UINT64_MAX,7}, error[] = {1,1,1,UINT64_MAX,7};
    assert(!gilt_v2_wrap(full,4,out,5) && !memcmp(out,error,sizeof out));
    assert(!gilt_v2_count(out,5,&count,1) && count == 7);
    uint64_t invalid[][4] = {
        {2,0,0,0}, {1,3,0,0}, {1,2,2,0}, {0,0,256,0},
        {1,1,0,256}, {1,0,1,0}, {0,0,1,1}
    };
    for (size_t i = 0; i < sizeof invalid / sizeof *invalid; ++i) {
        assert(gilt_v2_wrap(invalid[i],4,out,5) == GILT_V2_INVALID_ARGUMENT);
        assert(!memcmp(out,error,sizeof out));
    }
    assert(gilt_v2_wrap(NULL,4,out,5) == GILT_V2_INVALID_ARGUMENT);
    assert(gilt_v2_wrap(ok,4,NULL,5) == GILT_V2_INVALID_ARGUMENT);
    assert(gilt_v2_wrap(ok,3,out,5) == GILT_V2_INVALID_ARGUMENT);
    assert(gilt_v2_wrap(ok,4,out,6) == GILT_V2_INVALID_ARGUMENT);
    assert(!memcmp(out,error,sizeof out));
    assert(!gilt_v2_wrap(ok,4,out,5) && !memcmp(out,success,sizeof out));
}
"#,
    );
}
