use std::{fs, path::Path, process::Command};

fn build(dir: &Path, name: &str, source: &str, kind: &str) -> (String, String) {
    let file = format!("{name}.gilt");
    let baseline = format!("{name}.json");
    let echo = "fn echo(x:u64)->u64 requires x>0; ensures result==x; {x}";
    let flag = "fn flag(x:bool)->bool requires x; {true}";
    let reviewed = match name {
        "echo" => echo.to_string(),
        "flag" => flag.to_string(),
        "lib" => format!(
            "{echo}\n{flag}\nfn high(x:u64)->u64 {{18446744073709551615}}\nfn byte(x:u8)->u8 {{255}}"
        ),
        _ => unreachable!(),
    };
    fs::write(dir.join("reviewed.gilt"), reviewed).unwrap();
    fs::write(dir.join(&file), source).unwrap();
    let gilt = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        output.stdout
    };
    gilt(&["baseline", "reviewed.gilt", "--out", &baseline]);
    let report: serde_json::Value = serde_json::from_slice(&gilt(&[
        "build",
        &file,
        "--baseline",
        &baseline,
        "--target",
        "linux-arm64",
        "--emit",
        kind,
        "--backend",
        "direct",
        "--out",
        name,
    ]))
    .unwrap();
    assert_eq!(report["source_proof"]["status"], "passed");
    let file = if kind == "object" {
        "program.o"
    } else {
        "libprogram.so"
    };
    let image = fs::read(dir.join(name).join(file)).unwrap();
    assert_eq!(&image[..7], b"\x7fELF\x02\x01\x01");
    assert_eq!(
        u16::from_le_bytes(image[16..18].try_into().unwrap()),
        if kind == "object" { 1 } else { 3 }
    );
    assert_eq!(u16::from_le_bytes(image[18..20].try_into().unwrap()), 183);
    let artifacts = report["artifacts"].as_array().unwrap();
    assert_eq!(artifacts.len(), 2);
    for artifact in artifacts {
        assert_eq!(artifact["target"], "linux-arm64");
        assert_eq!(artifact["abi"], "aarch64-linux-aapcs64-gilt-v1");
        assert_eq!(artifact["execution"], "not-run");
        assert_eq!(artifact["translation_validation"], "not-run");
        assert_eq!(artifact["backend"], "direct");
        assert_eq!(
            artifact["sha256"],
            gilt::baseline::hash(
                fs::read(dir.join(name).join(artifact["path"].as_str().unwrap())).unwrap()
            )
        );
    }
    let artifact = artifacts.iter().find(|a| a["path"] == file).unwrap();
    (
        format!("{name}/{file}"),
        artifact["sha256"].as_str().unwrap().to_owned(),
    )
}

#[test]
#[ignore = "requires Z3"]
fn unsupported_wide_precondition_blocks_both_library_formats() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(
        dir.join("wide.gilt"),
        "fn echo(x: u64) -> u64 requires x > 1; ensures result == x; { x }",
    )
    .unwrap();
    let gilt = env!("CARGO_BIN_EXE_gilt");
    fs::write(
        dir.join("reviewed.gilt"),
        "fn echo(x:u64)->u64 requires x>1; ensures result==x; {x}",
    )
    .unwrap();
    assert!(
        Command::new(gilt)
            .current_dir(dir)
            .args(["baseline", "reviewed.gilt", "--out", "wide.json"])
            .status()
            .unwrap()
            .success()
    );
    for kind in ["object", "sharedlib"] {
        let output = Command::new(gilt)
            .current_dir(dir)
            .args([
                "build",
                "wide.gilt",
                "--baseline",
                "wide.json",
                "--target",
                "linux-arm64",
                "--emit",
                kind,
                "--out",
                kind,
            ])
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("supports only requires x > 0"),
            "{output:?}"
        );
        assert!(!dir.join(kind).exists());
    }
}

#[test]
#[ignore = "requires Z3 and Linux ARM64 cc or GILT_ARM64_IMAGE with Podman and QEMU"]
fn arm64_object_and_available_client() {
    client(
        "object",
        "cc -std=c11 -Werror client.c echo/program.o flag/program.o -o client",
    );
}

#[test]
#[ignore = "requires Z3 and Linux ARM64 cc or GILT_ARM64_IMAGE with Podman and QEMU"]
fn arm64_shared_library_and_available_client() {
    client(
        "sharedlib",
        "cc -std=c11 -Werror -DSHARED client.c -ldl -o client",
    );
}

fn client(kind: &str, compile: &str) {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let echo = "fn echo(x: u64) -> u64 requires x > 0; ensures result == x; { x }";
    let flag = "fn flag(x: bool) -> bool requires x; { x }";
    let artifacts = if kind == "sharedlib" {
        vec![build(
            dir,
            "lib",
            &format!(
                "{echo}\n{flag}\nfn high(x: u64) -> u64 {{ 18446744073709551615 }}\nfn byte(x: u8) -> u8 {{ 255 }}"
            ),
            kind,
        )]
    } else {
        vec![
            build(dir, "echo", echo, kind),
            build(dir, "flag", flag, kind),
        ]
    };
    fs::write(
        dir.join("client.c"),
        r#"#ifdef SHARED
#include "lib/program.h"
#include <dlfcn.h>
_Static_assert(_Generic(&gilt_abi_version, uint32_t (*)(void): 1), "version signature");
#else
#include "echo/program.h"
#include "flag/program.h"
#endif
#include <stddef.h>
_Static_assert(_Generic(&gilt_v1_echo, int32_t (*)(uint64_t, uint64_t *): 1), "echo signature");
_Static_assert(_Generic(&gilt_v1_flag, int32_t (*)(uint8_t, uint8_t *): 1), "flag signature");
int main(void) {
#ifdef SHARED
    void *lib = dlopen("./lib/libprogram.so", RTLD_NOW | RTLD_LOCAL);
    if (!lib) return 7;
    uint32_t (*version)(void) = dlsym(lib, "gilt_abi_version");
    if (!version || version() != 1) return 8;
    int32_t (*echo)(uint64_t, uint64_t *) = dlsym(lib, "gilt_v1_echo");
    int32_t (*flag)(uint8_t, uint8_t *) = dlsym(lib, "gilt_v1_flag");
    int32_t (*high)(uint64_t, uint64_t *) = dlsym(lib, "gilt_v1_high");
    int32_t (*byte)(uint8_t, uint8_t *) = dlsym(lib, "gilt_v1_byte");
    if (!echo || !flag || !high || !byte) return 9;
    uint64_t wide = 0;
    uint8_t small = 0;
    if (high(42, &wide) || wide != UINT64_MAX || byte(0, &small) || small != 255) return 10;
#else
    int32_t (*echo)(uint64_t, uint64_t *) = gilt_v1_echo;
    int32_t (*flag)(uint8_t, uint8_t *) = gilt_v1_flag;
#endif
    uint64_t out = 17;
    if (echo(0, &out) != 2 || out != 17) return 1;
    if (echo(UINT64_MAX, &out) || out != UINT64_MAX) return 2;
    if (echo(42, NULL) != 1) return 3;
    if (echo(UINT64_C(0x8000000000000001), &out) || out != UINT64_C(0x8000000000000001)) return 4;
    for (int i = 0; i <= 255; ++i) {
        if (i == 1) continue;
        uint8_t byte = 17;
        if (flag(i, &byte) != (i ? 1 : 2) || byte != 17) return 5;
        if (flag(1, &byte) || byte != 1) return 6;
    }
#ifdef SHARED
    return dlclose(lib);
#else
    return 0;
#endif
}
"#,
    )
    .unwrap();
    let mut runner = if let Some(image) = std::env::var_os("GILT_ARM64_IMAGE") {
        let mut cmd = Command::new("podman");
        cmd.args([
            "run",
            "--rm",
            "--pull=never",
            "--network=none",
            "--read-only",
            "--arch",
            "arm64",
            "-v",
        ])
        .arg(format!("{}:/in:ro,Z", dir.display()))
        .args(["--tmpfs", "/work:exec", "-w", "/work"])
        .arg(image)
        .args([
            "sh",
            "-ec",
            &format!("cp -r /in/. . && {compile} && ./client"),
        ]);
        cmd
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        let mut cmd = Command::new("sh");
        cmd.current_dir(dir)
            .args(["-ec", &format!("{compile} && ./client")]);
        cmd
    } else {
        println!(
            "{}",
            serde_json::json!({"target":"linux-arm64","emit":kind,"execution":"not-run","status":"unavailable"})
        );
        return;
    };
    let status = runner.status().unwrap();
    assert!(status.success(), "{status}");
    let artifacts = artifacts
        .into_iter()
        .map(|(path, sha256)| {
            assert_eq!(
                gilt::baseline::hash(fs::read(dir.join(&path)).unwrap()),
                sha256
            );
            serde_json::json!({"path":path,"sha256":sha256})
        })
        .collect::<Vec<_>>();
    let execution = if std::env::var_os("GILT_ARM64_IMAGE").is_some() {
        if cfg!(target_arch = "aarch64") {
            "container"
        } else {
            "emulated"
        }
    } else {
        "native"
    };
    println!(
        "{}",
        serde_json::json!({"target":"linux-arm64","emit":kind,"execution":execution,"artifacts":artifacts,"status":"passed"})
    );
}
