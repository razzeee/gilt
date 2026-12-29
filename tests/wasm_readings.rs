use std::{fs, process::Command};

#[test]
fn wasm_rounds_before_deciding_whether_a_reading_crosses_the_threshold() {
    let dir = tempfile::tempdir().unwrap();
    let source = include_str!("fixtures/wasm_readings.gilt");
    fs::write(dir.path().join("input.gilt"), source).unwrap();
    let reviewed = gilt::syntax::parse(source).unwrap();
    fs::write(
        dir.path().join("reviewed.json"),
        serde_json::to_vec(&gilt::baseline::snapshot(&reviewed)).unwrap(),
    )
    .unwrap();
    let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir.path())
        .args(
            "build input.gilt --baseline reviewed.json --target wasm --out out".split_whitespace(),
        )
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    assert!(
        Command::new("node")
            .current_dir(dir.path())
            .args(["-e", include_str!("fixtures/wasm_readings.cjs")])
            .status()
            .unwrap()
            .success()
    );
}
