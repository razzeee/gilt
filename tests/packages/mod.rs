use std::{path::Path, process::Command};

pub fn runtime(root: &Path, source: &str, args: &[&str], success: bool) -> String {
    let result = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(root)
        .args(["runtime", source])
        .args(args)
        .output()
        .unwrap();
    assert_eq!(result.status.success(), success, "{result:?}");
    String::from_utf8(if success {
        result.stdout
    } else {
        result.stderr
    })
    .unwrap()
}
