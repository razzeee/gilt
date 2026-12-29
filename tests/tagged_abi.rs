#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::{fs, path::Path, process::Command};

#[test]
#[ignore = "requires Z3 and Clang"]
fn llvm_tagged_returns_preserve_case_and_extension_at_both_optimization_levels() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let gilt = env!("CARGO_BIN_EXE_gilt");
    fs::write(
        dir.join("reviewed.gilt"),
        "fn flip(x: Result<i8, u64>) -> Result<u64, i8> { Ok(0) }
         fn maybe(x: Option<i16>) -> Option<i16> { None }
         fn flag(x: Option<bool>) -> Result<bool, i16> { Ok(false) }
         fn mixed(x: Result<i32, u32>) -> Result<i32, u32> { Ok(0) }
         fn full(x: Result<i64, u64>) -> Result<i64, u64> { Ok(0) }",
    )
    .unwrap();
    run(
        dir,
        gilt,
        &["baseline", "reviewed.gilt", "--out", "trusted.json"],
    );
    fs::write(
        dir.join("policy.gilt"),
        "fn flip(x: Result<i8, u64>) -> Result<u64, i8> {
             match x { Err(n) => Ok(n), Ok(b) => Err(b) }
         }
         fn maybe(x: Option<i16>) -> Option<i16> {
             match x { Some(n) => Some(n), None => None }
         }
         fn flag(x: Option<bool>) -> Result<bool, i16> {
             match x { None => Err(-32768), Some(b) => Ok(b) }
         }
         fn mixed(x: Result<i32, u32>) -> Result<i32, u32> { x }
         fn full(x: Result<i64, u64>) -> Result<i64, u64> { x }",
    )
    .unwrap();
    run(
        dir,
        gilt,
        &[
            "build",
            "policy.gilt",
            "--baseline",
            "trusted.json",
            "--emit",
            "sharedlib",
            "--backend",
            "llvm",
            "--out",
            "lib",
        ],
    );
    fs::write(dir.join("host.c"), r#"#include "lib/program.h"
#include <string.h>
typedef gilt_tagged_v1 value;
_Static_assert(sizeof(value) == 16 && _Alignof(value) == 8, "layout");
int main(void) {
    value out = {0};
    if (gilt_abi_version() != 1) return 1;
    for (int i = -128; i <= 127; ++i) {
        if (gilt_v1_flip((value){0,{0},i}, &out)) return 2;
        if (out.tag != 1) return 3;
        if (out.payload != (uint64_t)i) return 4;
    }
    if (gilt_v1_flip((value){1,{0},UINT64_MAX}, &out) || out.tag || out.payload != UINT64_MAX) return 5;
    if (gilt_v1_maybe((value){1,{0},INT16_MIN}, &out) || out.tag != 1 || out.payload != (uint64_t)INT16_MIN) return 6;
    if (gilt_v1_maybe((value){0}, &out) || memcmp(&out, &(value){0}, 16)) return 7;
    if (gilt_v1_mixed((value){0,{0},INT32_MIN}, &out) || out.tag || out.payload != (uint64_t)INT32_MIN) return 8;
    if (gilt_v1_mixed((value){1,{0},UINT32_MAX}, &out) || out.tag != 1 || out.payload != UINT32_MAX) return 9;
    if (gilt_v1_full((value){0,{0},INT64_MIN}, &out) || out.tag || out.payload != (uint64_t)INT64_MIN) return 10;
    if (gilt_v1_flag((value){0}, &out) || out.tag != 1 || out.payload != (uint64_t)INT16_MIN) return 12;
    if (gilt_v1_flag((value){1,{0},1}, &out) || out.tag || out.payload != 1) return 13;
    value sentinel = {17,{1,2,3,4,5,6,7},42};
    out = sentinel;
    if (gilt_v1_flip((value){0,{0},255}, &out) != 1 ||
        gilt_v1_flip((value){1,{1},0}, &out) != 1 ||
        gilt_v1_flip((value){2}, &out) != 1 ||
        gilt_v1_mixed((value){1,{0},UINT64_MAX}, &out) != 1 ||
        gilt_v1_maybe((value){0,{0},1}, &out) != 1 ||
        gilt_v1_flag((value){1,{0},2}, &out) != 1 ||
        gilt_v1_full((value){0}, NULL) != 1 || memcmp(&out, &sentinel, 16)) return 11;
    value good = {1,{0},UINT64_MAX};
    return gilt_v1_full(good, &out) || memcmp(&good, &out, 16);
}
"#).unwrap();
    run(
        dir,
        "clang",
        &["-std=c11", "host.c", "lib/libprogram.so", "-o", "host"],
    );
    run(dir, "./host", &[]);
    let ir = fs::read_to_string(dir.join("lib/program.ll")).unwrap();
    for level in ["-O0", "-O2"] {
        for (variant, expected) in [
            (ir.clone(), 0),
            (
                ir.replacen("store i64 1, ptr %output", "store i64 0, ptr %output", 1),
                3,
            ),
            (ir.replacen("sext i8 ", "zext i8 ", 1), 4),
        ] {
            fs::write(dir.join("variant.ll"), variant).unwrap();
            run(
                dir,
                "clang",
                &[
                    level,
                    "-shared",
                    "-fPIC",
                    "variant.ll",
                    "-o",
                    "lib/libprogram.so",
                ],
            );
            let result = Command::new("./host").current_dir(dir).output().unwrap();
            assert_eq!(result.status.code(), Some(expected), "{level}: {result:?}");
        }
    }
}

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
