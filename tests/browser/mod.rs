use std::{path::Path, process::Command};

pub fn build(view: &Path, out: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_gilt"));
    command
        .args([
            "build",
            "examples/transfer.proof",
            "--baseline",
            "examples/transfer.contracts.json",
            "--target",
            "web",
            "--view",
        ])
        .arg(view)
        .arg("--out")
        .arg(out);
    command
}

pub fn node(dir: &Path) -> Command {
    let mut command = Command::new("node");
    command.current_dir(dir).args(["--input-type=module", "-e"]);
    command
}
