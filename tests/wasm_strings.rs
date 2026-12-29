use std::{fs, process::Command};

#[test]
fn wasm_host_owns_utf8_results_until_release() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("labels.gilt"),
        include_str!("fixtures/wasm_strings.gilt"),
    )
    .unwrap();
    for args in [
        "baseline labels.gilt --out reviewed.json",
        "build labels.gilt --baseline reviewed.json --target wasm --out out",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir.path())
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert!(output.status.success(), "{args}: {output:?}");
    }
    assert!(
        Command::new("node")
            .current_dir(dir.path())
            .args(["-e", include_str!("fixtures/wasm_strings.cjs")])
            .status()
            .unwrap()
            .success()
    );
}
