#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::{fs, process::Command};

#[test]
#[ignore = "requires Z3, binutils and GCC"]
fn load_versioned_functions_and_recover_after_foreign_errors() {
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
         fn flag(x: bool) -> bool ensures result; { true }",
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
            "--emit",
            "sharedlib",
            "--out",
            "lib",
        ],
    );
    let report: serde_json::Value = serde_json::from_str(&built).unwrap();
    assert_eq!(report["source_proof"]["status"], "passed");
    assert_eq!(report["artifacts"][0]["path"], "libprogram.so");
    assert_eq!(report["artifacts"][0]["abi"], "x86_64-linux-sysv-gilt-v1");
    assert_eq!(report["artifacts"][0]["execution"], "not-run");
    assert_eq!(report["artifacts"][0]["translation_validation"], "not-run");
    assert_eq!(report["artifacts"][1]["path"], "program.h");
    let image = fs::read(dir.join("lib/libprogram.so")).unwrap();
    assert_eq!(
        report["artifacts"][0]["sha256"],
        gilt::baseline::hash(&image)
    );
    assert_eq!(&image[..7], b"\x7fELF\x02\x01\x01");
    assert_eq!(u16::from_le_bytes(image[16..18].try_into().unwrap()), 3);
    assert_eq!(u16::from_le_bytes(image[18..20].try_into().unwrap()), 62);
    let symbols = run("nm", &["-D", "--defined-only", "lib/libprogram.so"]);
    let mut exports: Vec<_> = symbols
        .lines()
        .map(|s| s.split_whitespace().last().unwrap())
        .collect();
    exports.sort_unstable();
    assert_eq!(
        exports,
        ["gilt_abi_version", "gilt_v1_echo", "gilt_v1_flag"]
    );
    assert!(!run("readelf", &["-d", "lib/libprogram.so"]).contains("TEXTREL"));
    fs::write(
        dir.join("host.c"),
        r#"#include "program.h"
#include <dlfcn.h>
#include <stddef.h>
typedef int32_t (*call)(uint8_t, uint8_t *);
typedef uint32_t (*version)(void);
_Static_assert(_Generic(&gilt_abi_version, version: 1), "version signature");
int main(void) {
    void *lib = dlopen("./lib/libprogram.so", RTLD_NOW | RTLD_LOCAL);
    if (!lib) return 1;
    version abi = dlsym(lib, "gilt_abi_version");
    if (!abi || abi() != 1) return 2;
    call echo = dlsym(lib, "gilt_v1_echo");
    call flag = dlsym(lib, "gilt_v1_flag");
    if (!echo || !flag) return 3;
    uint8_t out = 17;
    if (echo(1, NULL) != 1) return 4;
    if (echo(0, &out) != 2 || out != 17) return 5;
    for (int i = 2; i <= 255; ++i)
        if (flag(i, &out) != 1 || out != 17) return 6;
    for (int i = 0; i <= 1; ++i) {
        out = 17;
        if (flag(i, &out) != 0 || out != 1) return 7;
    }
    for (int i = 255; i > 0; --i)
        if (echo(i, &out) != 0 || out != i) return 8;
    return dlclose(lib);
}
"#,
    )
    .unwrap();
    run(
        "gcc",
        &[
            "-std=c11", "-Werror", "-Ilib", "host.c", "-ldl", "-o", "host",
        ],
    );
    run("./host", &[]);
}
