#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

#[path = "fixtures/translation.rs"]
mod fixtures;
use fixtures::{gilt, reviewed};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

const POLICY: &[&str] = &["covers", "transfer", "below"];
const SOURCE: &str =
    "fn covers(balance: u64, amount: u64) -> bool ensures true; { amount <= balance }
fn transfer(balance: u64, amount: u64, limit: u64) -> bool ensures true; {
    amount > 0 && covers(balance, amount) && amount <= limit
}
fn below(balance: u64, amount: u64) -> bool ensures true; { amount < balance }";

fn build(dir: &Path, source: &str, contracts: &[&str]) -> Value {
    fs::write(dir.join("policy.gilt"), source).unwrap();
    reviewed(&dir.join("contracts.json"), contracts);
    serde_json::from_slice(&gilt(
        dir,
        &[
            "build",
            "policy.gilt",
            "--baseline",
            "contracts.json",
            "--backend",
            "direct",
            "--require-translation-validation",
            "--out",
            "app",
        ],
        true,
    ))
    .unwrap()
}

fn execute(dir: &Path, input: &str) -> (i32, String) {
    let mut child = Command::new(dir.join("app/program"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "{input}").unwrap();
    let out = child.wait_with_output().unwrap();
    (
        out.status.code().unwrap(),
        String::from_utf8(out.stdout).unwrap(),
    )
}

#[test]
#[ignore = "requires Z3"]
fn guarded_transfer_checks_every_public_entry() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let report = build(dir, SOURCE, POLICY);
    let artifact = &report["artifacts"][0];
    assert_eq!(report["source_proof"]["status"], "passed");
    assert_eq!(artifact["execution"], "not-run");
    assert_eq!(artifact["certificate_replay"], "not-run");
    assert_eq!(artifact["translation_validation"], "passed");
    let entries = artifact["translation_entries"].as_array().unwrap();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[1]["function"], "transfer");
    assert_eq!(
        entries[1]["inputs_checked"],
        "6277101735386680763835789423207666416102355444464034512896"
    );
    let m = u64::MAX;
    for (record, expected) in [
        (format!("0 {m} {m}"), "1\n"),
        (format!("1 {m} {m} {m}"), "1\n"),
        (format!("1 {m} {m} 1"), "0\n"),
        (format!("1 {m} 0 {m}"), "0\n"),
        (format!("2 {m} {m}"), "0\n"),
    ] {
        assert_eq!(execute(dir, &record), (0, expected.into()));
    }
    assert_eq!(execute(dir, "4294967297 1 1 1"), (4, String::new()));
}

fn changed(dir: &Path, image: &[u8], status: &str) -> Value {
    fs::write(dir.join("app/program"), image).unwrap();
    let report: Value = serde_json::from_slice(&gilt(
        dir,
        &["validate-translation", "policy.gilt", "app/program"],
        false,
    ))
    .unwrap();
    assert_eq!(report["translation_validation"], status, "{report}");
    assert_eq!(report["sha256"], format!("{:x}", Sha256::digest(image)));
    for key in ["execution", "source_proof", "certificate_replay"] {
        assert_eq!(report[key], "not-run");
    }
    report
}

fn call_site(image: &[u8]) -> usize {
    let args = [0xff, 0xb5, 32, 0, 0, 0, 0xff, 0xb5, 24, 0, 0, 0, 0xe8];
    image.windows(args.len()).position(|w| w == args).unwrap() + 12
}

#[test]
#[ignore = "requires Z3"]
fn standalone_replay_compares_computation_even_when_a_callee_contract_is_false() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    build(dir, SOURCE, POLICY);
    let mut image = fs::read(dir.join("app/program")).unwrap();
    let site = call_site(&image);
    image.swap(site - 10, site - 4);
    let source = SOURCE.replacen("ensures true", "ensures false", 1);
    fs::write(dir.join("policy.gilt"), &source).unwrap();
    let report = changed(dir, &image, "failed");
    assert_eq!(report["function"], "transfer");
    assert_eq!(
        report["expression"]["start"],
        source.find("covers(balance, amount)").unwrap()
    );
    let [b, a, l] = [0, 1, 2].map(|i| report["input"][i].as_u64().unwrap());
    assert_eq!(report["expected"], u64::from(a > 0 && a <= b && a <= l));
    assert_eq!(report["actual"], execute(dir, &format!("1 {b} {a} {l}")).1);
    let proof: Value =
        serde_json::from_slice(&gilt(dir, &["prove", "policy.gilt", "--json"], false)).unwrap();
    assert_eq!(proof["diagnostics"][0]["code"], "postcondition", "{proof}");
}

#[test]
#[ignore = "requires Z3"]
fn swapped_arguments_and_retargeted_call_disagree_at_the_call_expression() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let build = build(dir, SOURCE, POLICY);
    let original = fs::read(dir.join("app/program")).unwrap();
    let site = call_site(&original);
    let below = original
        .windows(4)
        .rposition(|w| w == [0x55, 0x48, 0x89, 0xe5])
        .unwrap();
    for swap in [true, false] {
        let mut image = original.clone();
        if swap {
            image.swap(site - 10, site - 4);
        } else {
            image[site + 1..site + 5]
                .copy_from_slice(&(below as i32 - site as i32 - 5).to_le_bytes());
        }
        let report = changed(dir, &image, "failed");
        assert_eq!(report["source_sha256"], build["source_sha256"]);
        assert_eq!(report["entry"], 1);
        assert_eq!(report["function"], "transfer");
        let span = &report["expression"];
        assert_eq!(
            &SOURCE
                [span["start"].as_u64().unwrap() as usize..span["end"].as_u64().unwrap() as usize],
            "covers(balance, amount)"
        );
        let args = &report["input"];
        let [b, a, l] = [0, 1, 2].map(|i| args[i].as_u64().unwrap());
        let expected = u64::from(a > 0 && a <= b && a <= l);
        assert_eq!(report["expected"], expected);
        let (exit, stdout) = execute(dir, &format!("1 {b} {a} {l}"));
        assert_eq!(exit, 0);
        assert_eq!(stdout, format!("{}\n", 1 - expected));
        assert_eq!(report["actual"], stdout);
    }
}

#[test]
#[ignore = "requires Z3"]
fn dispatch_targets_and_return_state_must_resolve_exactly() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    build(dir, SOURCE, POLICY);
    let original = fs::read(dir.join("app/program")).unwrap();
    let site = call_site(&original);
    let find = |bytes: &[u8]| {
        original
            .windows(bytes.len())
            .position(|w| w == bytes)
            .unwrap()
    };
    let dispatch = find(&[0x48, 0x81, 0xfb, 1, 0, 0, 0]);
    let ret = find(&[0xc9, 0xc2, 16, 0]);
    let public_call = find(&[0xe8, 5, 0, 0, 0, 0xe9]);
    for at in [
        site + 1,
        site + 5,
        public_call + 1,
        dispatch + 3,
        dispatch + 9,
        ret,
        ret + 2,
    ] {
        let mut image = original.clone();
        image[at] ^= 1;
        changed(dir, &image, "unsupported");
    }
    let mut image = original.clone();
    let caller = original[..site]
        .windows(4)
        .rposition(|w| w == [0x55, 0x48, 0x89, 0xe5])
        .unwrap();
    image[site + 1..site + 5].copy_from_slice(&(caller as i32 - site as i32 - 5).to_le_bytes());
    changed(dir, &image, "unsupported");
}

#[test]
#[ignore = "requires Z3"]
fn forward_call_preserves_a_pending_operand_and_propagates_a_callee_trap() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let source = "fn allowed(x: u64, limit: u64) -> bool ensures true; { x == 18446744073709551615 && limit >= left(x, 1) }
fn left(x: u64, y: u64) -> u64 ensures true; { if x >= y { x - y } else { 0 } }";
    let build = build(dir, source, &["allowed", "left"]);
    let mut image = fs::read(dir.join("app/program")).unwrap();
    let sub = image
        .windows(5)
        .position(|w| w == [0x59, 0x58, 0x48, 0x29, 0xc8])
        .unwrap();
    image[sub + 3] = 1;
    let report = changed(dir, &image, "failed");
    assert_eq!(report["source_sha256"], build["source_sha256"]);
    assert_eq!(report["entry"], 0);
    let x = report["input"][0].as_u64().unwrap();
    let limit = report["input"][1].as_u64().unwrap();
    assert_eq!(x, u64::MAX);
    assert_eq!(report["expected"], u64::from(limit >= x - 1));
    assert_eq!(report["exit"], 3);
    assert_eq!(execute(dir, &format!("0 {x} {limit}")), (3, String::new()));
}
