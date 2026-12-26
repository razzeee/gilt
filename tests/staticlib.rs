#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::{fs, process::Command};

#[test]
#[ignore = "requires Z3, binutils and GCC"]
fn link_one_archive_member_at_a_time() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let run = |tool: &str, args: &[&str]| {
        let output = Command::new(tool)
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{tool} {args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let gilt = env!("CARGO_BIN_EXE_gilt");
    fs::write(
        dir.join("bytes.gilt"),
        "fn echo(x: u8) -> u8 requires x > 0; ensures result == x; { x }
         fn answer(x: u8) -> u8 requires x > 0; ensures result == 42; { 42 }",
    )
    .unwrap();
    run(gilt, &["baseline", "bytes.gilt", "--out", "trusted.json"]);
    let built = run(
        gilt,
        &[
            "build",
            "bytes.gilt",
            "--baseline",
            "trusted.json",
            "--target",
            "all",
            "--emit",
            "staticlib",
            "--out",
            "lib",
        ],
    );
    let report: serde_json::Value = serde_json::from_str(&built).unwrap();
    assert_eq!(report["targets"], serde_json::json!(["native"]));
    assert_eq!(report["source_proof"]["status"], "passed");
    assert_eq!(report["artifacts"][0]["path"], "libprogram.a");
    assert_eq!(report["artifacts"][0]["abi"], "x86_64-linux-sysv-gilt-v1");
    assert_eq!(report["artifacts"][1]["path"], "program.h");
    for artifact in report["artifacts"].as_array().unwrap() {
        let file = dir.join("lib").join(artifact["path"].as_str().unwrap());
        assert_eq!(
            artifact["sha256"],
            gilt::baseline::hash(fs::read(file).unwrap())
        );
        assert_eq!(artifact["execution"], "not-run");
    }
    assert_eq!(run("ar", &["t", "lib/libprogram.a"]).lines().count(), 2);
    for (name, expected) in [("echo", 255), ("answer", 42)] {
        fs::write(
            dir.join("client.c"),
            format!(
                r#"#include "program.h"
int main(void) {{
    uint8_t result = 17;
    if (gilt_v1_{name}(0, &result) != GILT_V1_PRECONDITION_FAILED || result != 17)
        return 2;
    return gilt_v1_{name}(255, &result) != 0 || result != {expected};
}}
"#
            ),
        )
        .unwrap();
        run(
            "gcc",
            &[
                "-std=c11",
                "-Werror",
                "-Ilib",
                "client.c",
                "-Llib",
                "-lprogram",
                "-o",
                "client",
            ],
        );
        run("./client", &[]);
        let symbols = run("nm", &["-g", "--defined-only", "client"]);
        let exports: Vec<_> = symbols
            .split_whitespace()
            .filter(|s| s.starts_with("gilt_v1_"))
            .collect();
        assert_eq!(exports, [format!("gilt_v1_{name}")]);
    }
}
