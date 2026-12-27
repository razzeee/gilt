#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

#[path = "fixtures/translation.rs"]
mod fixtures;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::Command};

const SOURCE: &str = "fn small(x: u8) -> bool ensures result == (x < 42); { x < 42 }\n";
const CALL: &[u8] = include_bytes!("fixtures/llvm-call.elf");
const INLINE: &[u8] = include_bytes!("fixtures/llvm-inline.elf");

fn same_runner(image: &[u8], fixture: &[u8], body: std::ops::Range<usize>) -> bool {
    image.len() >= 0x2034
        && image[..0x328] == fixture[..0x328]
        && image[0x33c..body.start] == fixture[0x33c..body.start]
        && image[body.end..0x2034] == fixture[body.end..0x2034]
}

fn reject_broken_linkage(dir: &Path, path: &str, original: &[u8], link: usize, imm: usize) {
    for offset in [24, 0x10ab, link, imm - 1] {
        let mut bad = original.to_vec();
        bad[offset] ^= 1;
        fs::write(dir.join(path), bad).unwrap();
        let rejected = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args(["validate-translation", "test.gilt", path])
            .output()
            .unwrap();
        assert_eq!(rejected.status.code(), Some(1));
        let report: Value = serde_json::from_slice(&rejected.stdout).unwrap();
        assert_eq!(report["translation_validation"], "unsupported");
        assert_eq!(report["inputs_checked"], 0);
    }
}

#[test]
fn reviewed_linked_layouts_check_all_bytes_without_host_tools() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(dir.join("test.gilt"), SOURCE).unwrap();
    for (fixture, form, imm, link) in [
        (CALL, "call", 0x1353, 0x13a9),
        (INLINE, "inline", 0x12ae, 0x1224),
    ] {
        let check = |bytes: &[u8], ok| {
            fs::write(dir.join("image"), bytes).unwrap();
            serde_json::from_slice::<Value>(&fixtures::gilt(
                dir,
                &["validate-translation", "test.gilt", "image"],
                ok,
            ))
            .unwrap()
        };
        let mut bytes = fixture.to_vec();
        bytes[0x328..0x33c].fill(0xaa);
        let report = check(&bytes, true);
        assert_eq!(report["entry_linkage"], form);
        assert_eq!(report["inputs_checked"], 256);
        assert_eq!(bytes[imm], 42);
        bytes[imm] = 43;
        let failure = check(&bytes, false);
        assert_eq!(failure["translation_validation"], "failed");
        assert_eq!(failure["input"], 42);
        assert_eq!(failure["expected"], false);
        assert_eq!(failure["actual"], "1\n");
        reject_broken_linkage(dir, "image", fixture, link, imm);
    }
}

#[test]
#[ignore = "requires Clang, GNU ld and Z3"]
fn linked_comparison_matches_every_byte_before_and_after_inlining() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let source = SOURCE;
    fs::write(dir.join("test.gilt"), source).unwrap();
    let gilt = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap()
    };
    fixtures::reviewed(&dir.join("trusted.json"), &["small"]);
    let args = [
        "build",
        "test.gilt",
        "--baseline",
        "trusted.json",
        "--backend",
        "llvm",
        "--out",
    ];
    let ordinary = gilt(&[&args[..], &["ordinary"]].concat());
    assert!(ordinary.status.success(), "{ordinary:?}");
    let ordinary_report: Value = serde_json::from_slice(&ordinary.stdout).unwrap();
    assert_eq!(
        ordinary_report["artifacts"][0]["translation_validation"],
        "not-run"
    );
    let host = fs::read(dir.join("ordinary/program")).unwrap();
    let optimized = same_runner(&host, INLINE, 0x12a9..0x12b3);
    let build = gilt(&[&args[..], &["app", "--require-translation-validation"]].concat());
    let mut receipt: Value = serde_json::from_slice(&build.stdout).unwrap();
    let artifact = &receipt["artifacts"][0];
    assert_eq!(receipt["source_proof"]["status"], "passed");
    if optimized {
        assert!(build.status.success(), "{receipt}");
        assert_eq!(artifact["translation_validation"], "passed");
        let published = fs::read(dir.join("app/program")).unwrap();
        assert_eq!(
            artifact["sha256"],
            format!("{:x}", Sha256::digest(published))
        );
    } else {
        assert_eq!(artifact["translation_validation"], "unsupported");
        assert_eq!(build.status.code(), Some(1));
        assert!(!dir.join("app").exists());
        eprintln!("unrecognized host runner: {artifact}");
    }
    let ir = fs::read(dir.join("ordinary/program.ll")).unwrap();
    assert!(
        Command::new("clang")
            .current_dir(dir)
            .args(["-O0", "ordinary/program.ll", "-o", "zero"])
            .status()
            .unwrap()
            .success()
    );
    let unoptimized = same_runner(&fs::read(dir.join("zero")).unwrap(), CALL, 0x1350..0x135d);
    let trusted = fs::read(dir.join("trusted.json")).unwrap();
    for (path, form, imm, link, supported) in [
        ("zero", "call", 0x1353, 0x13a9, unoptimized),
        (
            if optimized {
                "app/program"
            } else {
                "ordinary/program"
            },
            "inline",
            0x12ae,
            0x1224,
            optimized,
        ),
    ] {
        let output = gilt(&["validate-translation", "test.gilt", path]);
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        if !supported {
            assert_eq!(output.status.code(), Some(1));
            assert_eq!(report["translation_validation"], "unsupported", "{report}");
            eprintln!("unrecognized {form} layout: {report}");
            continue;
        }
        assert!(output.status.success(), "{report}");
        assert_eq!(report["translation_validation"], "passed");
        assert_eq!(report["entry_linkage"], form);
        assert_eq!(report["inputs_checked"], 256);
        assert_eq!(report["source_proof"], "not-run");
        assert_eq!(report["execution"], "not-run");
        assert_eq!(report["certificate_replay"], "not-run");
        assert!(report["translation_trust"].to_string().contains("printf"));
        let exe = dir.join(path);
        let original = fs::read(&exe).unwrap();
        assert_eq!(report["sha256"], format!("{:x}", Sha256::digest(&original)));
        let mut bytes = original.clone();
        assert_eq!(bytes[imm], 42);
        bytes[imm] = 43;
        fs::write(&exe, &bytes).unwrap();
        let digest = format!("{:x}", Sha256::digest(&bytes));
        receipt["artifacts"][0]["sha256"] = digest.clone().into();
        receipt["artifacts"][0]["path"] = exe.file_name().unwrap().to_str().unwrap().into();
        fs::write(exe.with_file_name("build.json"), receipt.to_string()).unwrap();
        let rejected = gilt(&["validate-translation", "test.gilt", path]);
        assert_eq!(rejected.status.code(), Some(1));
        let failure: Value = serde_json::from_slice(&rejected.stdout).unwrap();
        assert_eq!(failure["sha256"], digest);
        assert_eq!(failure["translation_validation"], "failed");
        assert_eq!(failure["function"], "small");
        assert_eq!(
            failure["expression"]["start"],
            source.rfind("x < 42").unwrap()
        );
        assert_eq!(failure["input"], 42);
        assert_eq!(failure["expected"], false);
        assert_eq!(failure["actual"], "1\n");
        assert_eq!(failure["execution"], "not-run");
        fs::write(dir.join("record"), format!("0 {}\n", failure["input"])).unwrap();
        let replay = Command::new(&exe)
            .stdin(fs::File::open(dir.join("record")).unwrap())
            .output()
            .unwrap();
        assert_eq!(replay.status.code(), Some(0));
        assert_eq!(replay.stdout, b"1\n");
        reject_broken_linkage(dir, path, &original, link, imm);
        assert_eq!(fs::read(dir.join("ordinary/program.ll")).unwrap(), ir);
        if optimized {
            assert_eq!(fs::read(dir.join("app/program.ll")).unwrap(), ir);
        }
        assert_eq!(fs::read(dir.join("trusted.json")).unwrap(), trusted);
        assert_eq!(fs::read_to_string(dir.join("test.gilt")).unwrap(), source);
    }
    let expired = gilt(
        &[
            &args[..],
            &[
                "expired",
                "--require-translation-validation",
                "--translation-timeout-ms",
                "0",
            ],
        ]
        .concat(),
    );
    assert_eq!(expired.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&expired.stdout).unwrap();
    assert_eq!(
        report["artifacts"][0]["translation_validation"],
        if optimized {
            "timed-out"
        } else {
            "unsupported"
        }
    );
    assert_eq!(report["artifacts"][0]["translation_timeout_ms"], 0);
    assert!(!dir.join("expired").exists());
    assert_eq!(fs::read(dir.join("ordinary/program")).unwrap(), host);
}
