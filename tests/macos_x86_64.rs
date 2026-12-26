use serde_json::Value;
use std::{fs, process::Command};

#[test]
#[ignore = "requires Z3"]
fn intel_mach_o_is_recorded_as_unexecuted() {
    let temp = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(temp.path())
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        output.stdout
    };
    fs::write(
        temp.path().join("invert.gilt"),
        "fn invert(x: u8) -> u8 ensures result + x == 255; { 255 - x }",
    )
    .unwrap();
    fs::write(
        temp.path().join("reviewed.gilt"),
        include_str!("invert-reviewed.gilt"),
    )
    .unwrap();
    run(&["baseline", "reviewed.gilt", "--out", "trusted.json"]);
    let output = run(&[
        "build",
        "invert.gilt",
        "--baseline",
        "trusted.json",
        "--target",
        "macos-x86_64",
        "--backend",
        "direct",
        "--emit",
        "exe",
        "--out",
        "app",
    ]);
    let report: Value = serde_json::from_slice(&output).unwrap();
    let artifact = &report["artifacts"][0];
    let image = fs::read(temp.path().join("app/program")).unwrap();
    assert_eq!(
        &image[..16],
        b"\xcf\xfa\xed\xfe\x07\0\0\x01\x03\0\0\0\x02\0\0\0"
    );
    assert_eq!(artifact["target"], "macos-x86_64");
    assert_eq!(artifact["abi"], "x86_64-apple-darwin");
    assert_eq!(artifact["backend"], "direct");
    assert_eq!(artifact["execution"], "not-run");
    assert_eq!(artifact["translation_validation"], "not-run");
    assert_eq!(artifact["sha256"], gilt::baseline::hash(image));
}
