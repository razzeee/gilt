use serde_json::Value;
use std::{fs, path::Path, process::Command};

const POLICY: &str = include_str!("../examples/labeled-sensor/policy.gilt");
const REVIEW: &str = include_str!("../examples/labeled-sensor/policy.contracts.json");
const GILT: &str = env!("CARGO_BIN_EXE_gilt");

fn sensor(source: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("policy.gilt"), source).unwrap();
    fs::write(dir.path().join("reviewed.json"), REVIEW).unwrap();
    dir
}

fn run(dir: &Path, tool: &str, args: &str, code: i32) -> Vec<u8> {
    let output = Command::new(tool)
        .current_dir(dir)
        .args(args.split_whitespace())
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(code),
        "{tool} {args}: {output:?}"
    );
    output.stdout
}

fn prove(source: &str, code: i32) -> Value {
    let dir = sensor(source);
    serde_json::from_slice(&run(
        dir.path(),
        GILT,
        "prove policy.gilt --baseline reviewed.json --json",
        code,
    ))
    .unwrap()
}

#[test]
#[ignore = "requires Z3"]
fn sensor_policy_proves_the_rounded_threshold() {
    let report = prove(POLICY, 0);
    assert_eq!(report["status"], "passed", "{report}");
    assert_eq!(report["functions"][0]["non_vacuity"], "sat");
    assert_eq!(report["functions"][0]["counterexample_query"], "unsat");
}

fn counterexample(from: &str, to: &str) -> Value {
    let (contract, body) = POLICY.split_once('{').unwrap();
    let broken = format!("{contract}{{{}", body.replace(from, to));
    let report = prove(&broken, 1);
    assert_eq!(
        report["diagnostics"][0]["code"], "postcondition",
        "{report}"
    );
    assert_eq!(report["functions"][0]["counterexample_replayed"], true);
    report["diagnostics"][0]["counterexample"].clone()
}

#[test]
#[ignore = "requires Z3"]
fn byte_limit_rejects_a_valid_multibyte_label() {
    let input = counterexample("label.scalar_count <= 3", "label.utf8_bytes <= 3");
    let label = input["label"].as_str().unwrap();
    assert!(label.chars().count() <= 3 && label.len() > 3, "{input}");
}

#[test]
#[ignore = "requires Z3"]
fn missing_finite_guard_accepts_positive_infinity() {
    let input = counterexample("reading.is_finite && ", "");
    assert_eq!(input["reading"]["bits"], "0x7f800000", "{input}");
}

#[test]
#[ignore = "requires GCC and Z3"]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn native_sensor_decisions() {
    let temp = sensor(POLICY);
    let dir = temp.path();
    run(
        dir,
        GILT,
        "build policy.gilt --baseline reviewed.json --backend c --emit sharedlib --out lib",
        0,
    );
    fs::write(
        dir.join("sensor.c"),
        include_str!("../examples/labeled-sensor/sensor.c"),
    )
    .unwrap();
    run(
        dir,
        "gcc",
        "-std=c11 -Wall -Werror -Ilib sensor.c -Llib -lprogram -Wl,-rpath,$ORIGIN/lib -o sensor",
        0,
    );
    run(dir, "./sensor", "", 0);
}

#[test]
#[ignore = "requires Node and Z3"]
fn browser_sensor_decisions() {
    let temp = sensor(POLICY);
    let dir = temp.path();
    run(
        dir,
        GILT,
        "build policy.gilt --baseline reviewed.json --target web --out web",
        0,
    );
    fs::write(
        dir.join("sensor.mjs"),
        include_str!("../examples/labeled-sensor/sensor.mjs"),
    )
    .unwrap();
    run(dir, "node", "sensor.mjs", 0);
}
