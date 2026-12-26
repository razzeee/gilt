#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::{fs, process::Command};

#[test]
#[ignore = "requires Z3 and GCC"]
fn foreign_calls_recover_after_invalid_values_and_failed_preconditions() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    for (name, source) in [
        ("flag", "fn flag(x: bool) -> bool requires x; { x }"),
        (
            "byte",
            "fn byte(x: u8) -> u8 requires x > 0; requires 100 / x >= 2; { 42 }",
        ),
    ] {
        let file = format!("{name}.gilt");
        let baseline = format!("{name}.json");
        fs::write(dir.join(&file), source).unwrap();
        for args in [
            vec!["baseline", &file, "--out", &baseline],
            vec![
                "build",
                &file,
                "--baseline",
                &baseline,
                "--emit",
                "object",
                "--out",
                name,
            ],
        ] {
            let result = Command::new(env!("CARGO_BIN_EXE_gilt"))
                .current_dir(dir)
                .args(args)
                .output()
                .unwrap();
            assert!(result.status.success(), "{result:?}");
        }
    }
    fs::write(
        dir.join("client.c"),
        r#"#include "flag/program.h"
#include "byte/program.h"
#include <stddef.h>
_Static_assert(GILT_V1_OK == 0 && GILT_V1_INVALID_ARGUMENT == 1 &&
               GILT_V1_PRECONDITION_FAILED == 2, "unexpected ABI status");
int main(void) {
    uint8_t out = 17;
    if (gilt_v1_flag(1, NULL) != 1) return 1;
    for (int i = 2; i <= 255; ++i)
        if (gilt_v1_flag(i, &out) != 1 || out != 17) return 2;
    if (gilt_v1_flag(0, &out) != 2 || out != 17) return 3;
    if (gilt_v1_flag(1, &out) != 0 || out != 1) return 4;
    for (int i = 255; i >= 0; --i) {
        out = 17;
        int32_t status = gilt_v1_byte(i, &out);
        if (i == 0 || i > 50) {
            if (status != 2 || out != 17) return 5;
        } else if (status != 0 || out != 42) return 6;
    }
    return gilt_v1_byte(50, &out) != 0 || out != 42;
}
"#,
    )
    .unwrap();
    assert!(
        Command::new("gcc")
            .current_dir(dir)
            .args([
                "-std=c11",
                "-Werror",
                "client.c",
                "flag/program.o",
                "byte/program.o",
                "-o",
                "client"
            ])
            .status()
            .unwrap()
            .success()
    );
    let status = Command::new(dir.join("client")).status().unwrap();
    assert!(status.success(), "{status}");
}

#[test]
#[ignore = "requires Z3, binutils and GCC"]
fn link_verified_object_from_c() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let source = dir.join("echo.gilt");
    let reviewed = "fn echo(x: u8) -> u8 ensures result == x; { x }";
    fs::write(&source, reviewed).unwrap();
    let gilt = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_gilt"));
        command.current_dir(dir);
        command
    };
    assert!(
        gilt()
            .args(["baseline", "echo.gilt", "--out", "trusted.json"])
            .status()
            .unwrap()
            .success()
    );
    let build = || {
        gilt()
            .args([
                "build",
                "echo.gilt",
                "--baseline",
                "trusted.json",
                "--target",
                "all",
                "--backend",
                "direct",
                "--emit",
                "object",
                "--out",
                "lib",
            ])
            .output()
            .unwrap()
    };
    let lib = dir.join("lib");
    fs::write(&source, reviewed.replace("{ x }", "{ 0 }")).unwrap();
    let failed = build();
    assert!(!failed.status.success());
    assert!(
        String::from_utf8_lossy(&failed.stdout).contains("postcondition"),
        "{failed:?}"
    );
    assert!(!lib.exists());
    fs::write(&source, reviewed).unwrap();
    let built = build();
    assert!(built.status.success(), "{built:?}");
    let report: serde_json::Value = serde_json::from_slice(&built.stdout).unwrap();
    assert_eq!(report["source_proof"]["status"], "passed");
    assert_eq!(report["artifacts"][0]["abi"], "x86_64-linux-sysv-gilt-v1");
    assert_eq!(report["artifacts"][0]["path"], "program.o");
    assert_eq!(report["artifacts"][1]["path"], "program.h");
    assert_eq!(report["artifacts"][2]["path"], "linux-arm64/program.o");
    assert_eq!(report["artifacts"][3]["path"], "linux-arm64/program.h");
    let symbols = Command::new("nm")
        .current_dir(&lib)
        .args(["-g", "--defined-only", "program.o"])
        .output()
        .unwrap();
    assert!(symbols.status.success());
    assert_eq!(
        String::from_utf8(symbols.stdout).unwrap().trim(),
        "0000000000000000 T gilt_v1_echo"
    );
    fs::write(
        lib.join("client.c"),
        r#"#include "program.h"
#include <stddef.h>
int main(void) {
    int32_t (*call)(uint8_t, uint8_t *) = gilt_v1_echo;
    if (call(42, NULL) != 1) return 1;
    for (int i = 0; i <= 255; ++i) {
        uint8_t bytes[] = {17, 0, 29};
        if (call(i, &bytes[1]) != 0 || bytes[1] != i) return 2;
        if (bytes[0] != 17 || bytes[2] != 29) return 3;
    }
    return 0;
}
"#,
    )
    .unwrap();
    assert!(
        Command::new("gcc")
            .current_dir(&lib)
            .args([
                "-std=c11",
                "-Werror",
                "client.c",
                "program.o",
                "-o",
                "client"
            ])
            .status()
            .unwrap()
            .success()
    );
    assert!(Command::new(lib.join("client")).status().unwrap().success());
}
