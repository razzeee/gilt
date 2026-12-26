#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fs, process::Command};

#[test]
#[ignore = "requires Z3"]
fn required_validation_rejects_the_whole_build_unless_every_artifact_passes() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(
        dir.join("fixed.gilt"),
        "fn fixed(x: u8) -> u8 ensures result == 213; { 213 }",
    )
    .unwrap();
    let gcc = dir.join("gcc");
    fs::write(
        &gcc,
        "#!/bin/sh\nif [ \"$1\" = -dumpmachine ]; then echo x86_64-linux-gnu; exit; fi\nwhile [ $# -gt 1 ] && [ \"$1\" != -o ]; do shift; done\ncp candidate \"$2\"\n",
    )
    .unwrap();
    fs::set_permissions(gcc, fs::Permissions::from_mode(0o755)).unwrap();
    let run = |args: &[&str], success| {
        let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .env(
                "PATH",
                format!("{}:{}", dir.display(), std::env::var("PATH").unwrap()),
            )
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.success(), success, "{output:?}");
        output.stdout
    };
    run(&["baseline", "fixed.gilt", "--out", "fixed.json"], true);
    let build = ["build", "fixed.gilt", "--baseline", "fixed.json", "--out"];
    let original: Value = serde_json::from_slice(&run(
        &[&build[..], &["original", "--backend", "direct"]].concat(),
        true,
    ))
    .unwrap();
    let elf = fs::read(dir.join("original/program")).unwrap();
    let manifest = fs::read(dir.join("original/build.json")).unwrap();
    let required = ["release", "--require-translation-validation"];
    let reject = |bytes: &[u8], extra: &[&str], status: &str| {
        fs::write(dir.join("candidate"), bytes).unwrap();
        let report: Value =
            serde_json::from_slice(&run(&[&build[..], &required, extra].concat(), false)).unwrap();
        assert!(!dir.join("release").exists());
        assert_eq!(report["source_proof"]["status"], "passed");
        assert_eq!(report["source_sha256"], original["source_sha256"]);
        assert_eq!(report["baseline_sha256"], original["baseline_sha256"]);
        assert_eq!(report["executables_validated"], false);
        let artifact = &report["artifacts"][0];
        assert_eq!(artifact["path"], "program");
        assert_eq!(artifact["target"], "native");
        assert_eq!(artifact["sha256"], format!("{:x}", Sha256::digest(bytes)));
        assert_eq!(artifact["execution"], "not-run");
        assert_eq!(artifact["translation_validation"], status);
        report
    };
    let multi = reject(
        &elf,
        &["--target", "native", "--target", "linux-arm64"],
        "passed",
    );
    let arm = &multi["artifacts"][1];
    assert_eq!(arm["path"], "linux-arm64/program");
    assert_eq!(arm["target"], "linux-arm64");
    assert_eq!(arm["translation_validation"], "unsupported");
    let mut wrong = elf.clone();
    let literal = wrong
        .windows(4)
        .position(|w| w == 213u32.to_le_bytes())
        .unwrap();
    wrong[literal] = 214;
    let failed = reject(&wrong, &[], "failed");
    assert_eq!(failed["artifacts"][0]["expected"], 213);
    assert_eq!(failed["artifacts"][0]["actual"], "214\n");
    let branch = wrong
        .windows(4)
        .position(|w| w == [0x85, 0xc0, 0x0f, 0x85])
        .unwrap();
    wrong[branch + 4..branch + 8].copy_from_slice(&(-8i32).to_le_bytes());
    reject(&wrong, &[], "incomplete");
    run(
        &[
            &build[..],
            &["original", "--require-translation-validation"],
        ]
        .concat(),
        false,
    );
    assert_eq!(fs::read(dir.join("original/program")).unwrap(), elf);
    assert_eq!(fs::read(dir.join("original/build.json")).unwrap(), manifest);
    reject(
        &elf,
        &["--backend", "direct", "--translation-timeout-ms", "0"],
        "timed-out",
    );
}

#[test]
#[ignore = "requires Z3"]
fn validate_final_elf_against_the_same_source_after_an_instruction_change() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let run = |args: &[&str], success| {
        let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.success(), success, "{output:?}");
        output.stdout
    };
    for (name, body) in [("echo", "x"), ("fixed", "213")] {
        let source = format!("{name}.gilt");
        let baseline = format!("{name}.json");
        let binary = format!("{name}/program");
        fs::write(
            dir.join(&source),
            format!("fn {name}(x: u8) -> u8 ensures result == {body}; {{ {body} }}"),
        )
        .unwrap();
        run(&["baseline", &source, "--out", &baseline], true);
        let mut build: Value = serde_json::from_slice(&run(
            &[
                "build",
                &source,
                "--baseline",
                &baseline,
                "--backend",
                "direct",
                "--out",
                name,
                "--require-translation-validation",
            ],
            true,
        ))
        .unwrap();
        let check = |success| -> Value {
            serde_json::from_slice(&run(&["validate-translation", &source, &binary], success))
                .unwrap()
        };
        let manifest = dir.join(name).join("build.json");
        let original = fs::read(&manifest).unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&original).unwrap(), build);
        assert_eq!(build["source_proof"]["status"], "passed");
        assert_eq!(build["executables_validated"], true);
        let artifact = &build["artifacts"][0];
        assert_eq!(artifact["translation_validation"], "passed");
        assert_eq!(artifact["inputs_checked"], 256);
        assert_eq!(artifact["execution"], "not-run");
        let passed = check(true);
        assert_eq!(fs::read(&manifest).unwrap(), original);
        assert_eq!(passed["translation_validation"], "passed");
        assert_eq!(passed["inputs_checked"], 256);
        assert_eq!(passed["sha256"], build["artifacts"][0]["sha256"]);
        assert_eq!(passed["source_sha256"], build["source_sha256"]);
        assert_eq!(passed["execution"], "not-run");
        assert_eq!(passed["source_proof"], "not-run");
        let path = dir.join(&binary);
        if name == "echo" {
            fs::write(
                dir.join("restricted.gilt"),
                "fn echo(x: u8) -> u8 requires x > 0; ensures result == x; { x }",
            )
            .unwrap();
            let unsupported: Value = serde_json::from_slice(&run(
                &["validate-translation", "restricted.gilt", &binary],
                false,
            ))
            .unwrap();
            assert_eq!(unsupported["translation_validation"], "unsupported");
            assert_eq!(unsupported["inputs_checked"], 0);
        } else {
            let mut elf = fs::read(&path).unwrap();
            let literal = elf
                .windows(4)
                .position(|w| w == 213u32.to_le_bytes())
                .unwrap();
            elf[literal] = 214;
            fs::write(&path, &elf).unwrap();
            let refreshed = format!("{:x}", Sha256::digest(&elf));
            build["artifacts"][0]["sha256"] = refreshed.clone().into();
            fs::write(&manifest, serde_json::to_vec(&build).unwrap()).unwrap();
            let failed = check(false);
            assert_ne!(passed["sha256"], refreshed);
            assert_eq!(failed["sha256"], refreshed);
            assert_eq!(failed["translation_validation"], "failed");
            assert_eq!(failed["function"], "fixed");
            assert_eq!(failed["input"], 0);
            assert_eq!(failed["expected"], 213);
            assert_eq!(failed["actual"], "214\n");
            let branch = elf
                .windows(4)
                .position(|w| w == [0x85, 0xc0, 0x0f, 0x85])
                .unwrap();
            elf[branch + 4..branch + 8].copy_from_slice(&(-8i32).to_le_bytes());
            fs::write(&path, &elf).unwrap();
            assert_eq!(check(false)["translation_validation"], "incomplete");
        }
        fs::write(path, b"\x7fELF").unwrap();
        assert_eq!(check(false)["translation_validation"], "unsupported");
    }
}
