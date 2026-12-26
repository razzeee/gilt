#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fs, process::Command};

#[test]
fn traps_and_short_circuiting_match_checked_byte_operations() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let binary = dir.join("program");
    let source = dir.join("policy.gilt");
    let validate = |success| -> Value {
        let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .arg("validate-translation")
            .arg(&source)
            .arg(&binary)
            .output()
            .unwrap();
        assert_eq!(output.status.success(), success, "{output:?}");
        serde_json::from_slice(&output.stdout).unwrap()
    };
    for (body, ty, traps) in [
        ("x + 1", "u8", 1),
        ("x - 3", "u8", 3),
        ("x * x", "u8", 240),
        ("255 / x", "u8", 1),
        ("255 % x", "u8", 1),
        ("!(x == 0 || 255 / x < 1) && x % x == 0", "bool", 0),
        ("(x + 1) - 1", "u8", 1),
    ] {
        let text = format!("fn policy(x: u8) -> {ty} ensures true; {{ {body} }}");
        fs::write(&source, &text).unwrap();
        let mut program = gilt::syntax::parse(&text).unwrap();
        gilt::engine::validate(&mut program).unwrap();
        let mut elf = gilt::runtime::direct(&program).unwrap();
        fs::write(&binary, &elf).unwrap();
        let passed = validate(true);
        assert_eq!(passed["inputs_checked"], 256);
        assert_eq!(passed["arithmetic_traps"], traps, "{body}");
        if body == "(x + 1) - 1" {
            let guard = elf
                .windows(8)
                .position(|w| w == [0x48, 0x3d, 255, 0, 0, 0, 0x0f, 0x87])
                .unwrap();
            elf[guard + 7] = 0x83;
            fs::write(&binary, &elf).unwrap();
            let report = validate(false);
            assert_eq!(report["translation_validation"], "failed");
            assert_eq!(report["input"], 254);
            assert_eq!(report["exit"], 3);
            assert_eq!(report["expected"], 254);
            assert_eq!(report["expression"]["end"], text.find(" - 1").unwrap());
            elf[guard + 7] = 0x87;
            elf[guard + 2..guard + 6].copy_from_slice(&256u32.to_le_bytes());
            fs::write(&binary, &elf).unwrap();
            let report = validate(false);
            assert_eq!(report["translation_validation"], "failed");
            assert_eq!(report["input"], 255);
            assert_eq!(report["expected"], "arithmetic trap");
            assert_eq!(report["expected_exit"], 3);
            assert_eq!(report["exit"], 0);
            assert_eq!(report["actual"], "255\n");
        }
    }
}

#[test]
#[ignore = "requires Z3"]
fn changed_condition_and_arithmetic_expose_the_first_wrong_byte() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let source = "fn next(x: u8) -> u8 ensures result > 0; { if x == 255 { 1 } else { x + 1 } }";
    fs::write(dir.join("next.gilt"), source).unwrap();
    let run = |args: &[&str], success| {
        let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.success(), success, "{output:?}");
        output.stdout
    };
    run(&["baseline", "next.gilt", "--out", "contracts.json"], true);
    let mut build: Value = serde_json::from_slice(&run(
        &[
            "build",
            "next.gilt",
            "--baseline",
            "contracts.json",
            "--backend",
            "direct",
            "--out",
            "app",
        ],
        true,
    ))
    .unwrap();
    let check = |success| -> Value {
        serde_json::from_slice(&run(
            &["validate-translation", "next.gilt", "app/program"],
            success,
        ))
        .unwrap()
    };
    assert_eq!(check(true)["inputs_checked"], 256);
    let path = dir.join("app/program");
    let original = fs::read(&path).unwrap();
    for (pattern, offset, replacement, input, expression, exit, stdout) in [
        (
            &[0x58, 0x85, 0xc0, 0x0f, 0x84][..],
            4,
            0x85,
            1,
            "x == 255",
            0,
            "1\n",
        ),
        (&[0x48, 0x01, 0xc8], 1, 0x29, 0, "x + 1", 3, ""),
    ] {
        let mut elf = original.clone();
        let pos = elf
            .windows(pattern.len())
            .position(|w| w == pattern)
            .unwrap();
        elf[pos + offset] = replacement;
        fs::write(&path, &elf).unwrap();
        let digest = format!("{:x}", Sha256::digest(&elf));
        build["artifacts"][0]["sha256"] = digest.clone().into();
        fs::write(
            dir.join("app/build.json"),
            serde_json::to_vec(&build).unwrap(),
        )
        .unwrap();
        let report = check(false);
        assert_eq!(report["sha256"], digest);
        assert_eq!(report["translation_validation"], "failed");
        assert_eq!(report["function"], "next");
        assert_eq!(report["input"], input);
        assert_eq!(report["expected"], input + 1);
        assert_eq!(
            report["expression"]["start"],
            source.find(expression).unwrap()
        );
        assert_eq!(
            report["expression"]["end"],
            source.find(expression).unwrap() + expression.len()
        );
        let record = dir.join("record");
        fs::write(&record, format!("0 {input}\n")).unwrap();
        let actual = Command::new(&path)
            .stdin(fs::File::open(record).unwrap())
            .output()
            .unwrap();
        assert_eq!(actual.status.code(), Some(exit));
        assert_eq!(actual.stdout, stdout.as_bytes());
        assert_eq!(report["exit"], exit);
        assert_eq!(report["actual"], stdout);
    }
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
