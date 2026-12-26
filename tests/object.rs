#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::{fs, process::Command};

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
