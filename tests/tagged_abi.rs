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

#[test]
#[ignore = "requires Z3"]
fn unsupported_tagged_exports_fail_before_publication() {
    let gilt = env!("CARGO_BIN_EXE_gilt");
    let reviewed = [
        "fn f(x:u8)->Option<u8> { None }",
        "fn f(x:Option<u8>,y:u8)->Option<u8> { Some(y) }",
        "fn f(x:Option<u8>)->Option<u8> { x }",
        "fn f(x:Option<u8>)->Option<u8> requires match x { None => false, Some(n) => true }; { None }",
    ];
    for (contract,source) in reviewed.into_iter().zip([
        "fn f(x: u8) -> Option<u8> { Some(x) }",
        "fn f(x: Option<u8>, y: u8) -> Option<u8> { x }",
        "fn f(x: Option<u8>) -> Option<u8> { None }",
        "fn f(x: Option<u8>) -> Option<u8> requires match x { None => false, Some(n) => true }; { x }",
    ]) {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        fs::write(dir.join("f.gilt"), source).unwrap();
        fs::write(dir.join("reviewed.gilt"),contract).unwrap();
        run(dir, gilt, &["baseline", "reviewed.gilt", "--out", "trusted.json"]);
        let output = Command::new(gilt)
            .current_dir(dir)
            .args([
                "build",
                "f.gilt",
                "--baseline",
                "trusted.json",
                "--emit",
                "object",
                "--out",
                "lib",
            ])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("tagged identity"),
            "{output:?}"
        );
        assert!(!dir.join("lib").exists());
    }
}

#[test]
#[ignore = "requires Z3 and GCC"]
fn tagged_calls_preserve_the_full_payload_and_recover_after_invalid_inputs() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let gilt = env!("CARGO_BIN_EXE_gilt");
    for (emit, artifact) in [
        ("object", "program.o"),
        ("staticlib", "libprogram.a"),
        ("sharedlib", "libprogram.so"),
    ] {
        let source = format!("{emit}.gilt");
        let baseline = format!("{emit}.json");
        let functions = match emit {
            "object" => "fn tagged(x: Option<u64>) -> Option<u64> { x }",
            "staticlib" => {
                "fn reply(x: Result<u64, bool>) -> Result<u64, bool> { x }
                 fn byte(x: u8) -> u8 { x }
                 fn optional(x: Option<i16>) -> Option<i16> { x }
                 fn pair(x: Result<u16, i32>) -> Result<u16, i32> { x }
                 fn count(x: Option<u32>) -> Option<u32> { x }"
            }
            _ => {
                "fn wide(x: Result<u8, u64>) -> Result<u8, u64> { x }
                 fn mixed(x: Result<i8, u8>) -> Result<i8, u8> { x }
                 fn full(x: Result<i64, u64>) -> Result<i64, u64> { x }"
            }
        };
        fs::write(dir.join(&source), functions).unwrap();
        let reviewed = match emit {
            "object" => "fn tagged(x:Option<u64>)->Option<u64> { x }",
            "staticlib" => {
                "fn reply(x:Result<u64,bool>)->Result<u64,bool> { x }
                 fn byte(x:u8)->u8 { x }
                 fn optional(x:Option<i16>)->Option<i16> { x }
                 fn pair(x:Result<u16,i32>)->Result<u16,i32> { x }
                 fn count(x:Option<u32>)->Option<u32> { x }"
            }
            _ => {
                "fn wide(x:Result<u8,u64>)->Result<u8,u64> { x }
                 fn mixed(x:Result<i8,u8>)->Result<i8,u8> { x }
                 fn full(x:Result<i64,u64>)->Result<i64,u64> { x }"
            }
        };
        fs::write(dir.join("reviewed.gilt"), reviewed).unwrap();
        run(
            dir,
            gilt,
            &["baseline", "reviewed.gilt", "--out", &baseline],
        );
        run(
            dir,
            gilt,
            &[
                "build",
                &source,
                "--baseline",
                &baseline,
                "--emit",
                emit,
                "--out",
                emit,
            ],
        );
        assert!(dir.join(emit).join(artifact).is_file());
    }
    fs::write(dir.join("host.c"), r#"#include "object/program.h"
#include "staticlib/program.h"
#include "sharedlib/program.h"
#include <stddef.h>
#include <string.h>
typedef gilt_tagged_v1 value;
typedef int32_t (*call)(value, value *);
_Static_assert(sizeof(value) == 16 && _Alignof(value) == 8, "size and alignment");
_Static_assert(offsetof(value, tag) == 0 && sizeof(((value *)0)->tag) == 1, "tag");
_Static_assert(offsetof(value, padding) == 1 && sizeof(((value *)0)->padding) == 7, "padding");
_Static_assert(offsetof(value, payload) == 8 && sizeof(((value *)0)->payload) == 8, "payload");
_Static_assert(GILT_V1_NONE == 0 && GILT_V1_SOME == 1 && GILT_V1_OK_TAG == 0 && GILT_V1_ERR == 1, "tags");
static int check(call f, value bad, value good) {
    value sentinel = {17, {1,2,3,4,5,6,7}, 42}, out = sentinel;
    if (f(good, NULL) != 1) return 1;
    if (f(bad, &out) != 1 || memcmp(&out, &sentinel, 16)) return 1;
    return f(good, &out) != 0 || memcmp(&out, &good, 16);
}
int main(void) {
    uint8_t byte = 0;
    if (gilt_abi_version() != 1 || gilt_v1_byte(255, &byte) || byte != 255) return 1;
    if (check(gilt_v1_tagged, (value){0,{0},1}, (value){1,{0},UINT64_MAX})) return 2;
    if (check(gilt_v1_reply, (value){1,{0},2}, (value){0,{0},UINT64_MAX})) return 3;
    if (check(gilt_v1_wide, (value){0,{0},256}, (value){1,{0},UINT64_MAX})) return 4;
    if (check(gilt_v1_wide, (value){0,{0},UINT64_MAX}, (value){0,{0},255})) return 5;
    for (int i = 2; i <= 255; ++i)
        if (check(gilt_v1_reply, (value){i,{0},0}, (value){1,{0},1})) return 6;
    for (int i = 0; i < 7; ++i) {
        value bad = {1,{0},0};
        bad.padding[i] = 128;
        if (check(gilt_v1_tagged, bad, (value){0})) return 7;
    }
    if (check(gilt_v1_mixed, (value){0,{0},255}, (value){1,{0},255})) return 8;
    if (check(gilt_v1_mixed, (value){1,{0},UINT64_MAX}, (value){0,{0},UINT64_MAX})) return 9;
    if (check(gilt_v1_mixed, (value){0,{0},128}, (value){0,{0},127})) return 10;
    if (check(gilt_v1_mixed, (value){0,{0},-129}, (value){0,{0},-128})) return 11;
    for (int tag = 0; tag <= 1; ++tag) {
        if (check(gilt_v1_full, (value){2,{0},0}, (value){tag,{0},UINT64_MAX})) return 12;
        if (check(gilt_v1_full, (value){255,{0},0}, (value){tag,{0},INT64_MIN})) return 13;
    }
    if (check(gilt_v1_optional, (value){0,{0},-1}, (value){1,{0},INT16_MIN})) return 14;
    if (check(gilt_v1_optional, (value){1,{0},32768}, (value){1,{0},INT16_MAX})) return 15;
    if (check(gilt_v1_pair, (value){0,{0},65536}, (value){0,{0},UINT16_MAX})) return 16;
    if (check(gilt_v1_pair, (value){1,{0},UINT32_MAX}, (value){1,{0},INT32_MIN})) return 17;
    if (check(gilt_v1_pair, (value){1,{0},-2147483649}, (value){1,{0},INT32_MAX})) return 18;
    if (check(gilt_v1_count, (value){1,{0},4294967296}, (value){1,{0},UINT32_MAX})) return 19;
    return 0;
}
"#).unwrap();
    run(
        dir,
        "gcc",
        &[
            "-std=c11",
            "-Werror",
            "host.c",
            "object/program.o",
            "staticlib/libprogram.a",
            "sharedlib/libprogram.so",
            "-o",
            "host",
        ],
    );
    run(dir, "./host", &[]);
}
