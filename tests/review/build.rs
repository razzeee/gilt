use std::{path::Path, process::Command};

#[path = "mod.rs"]
mod review;

pub fn build(dir: &Path, declarations: &str, args: &str) -> Vec<u8> {
    review::write(dir, declarations);
    let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir)
        .arg("build")
        .args(args.split_whitespace())
        .args(["--baseline", "reviewed.json"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{args}: {output:?}");
    output.stdout
}
