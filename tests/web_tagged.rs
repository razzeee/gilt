use std::{fs, process::Command};

#[test]
fn web_hosts_detect_tagged_integer_faults_that_generated_checks_accept() {
    let dir = tempfile::tempdir().unwrap();
    let source = include_str!("fixtures/web_tagged.gilt");
    let build = |name: &str, text: &str| {
        fs::write(dir.path().join("input.gilt"), text).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir.path())
            .args(["runtime", "input.gilt", "--emit", "module", "--out", name])
            .output()
            .unwrap();
        assert!(output.status.success(), "{name}: {output:?}");
    };
    build("good", source);
    build(
        "truncated",
        &source
            .replace("Err(n) => Err(n)", "Err(n) => Err(n % 4294967296)")
            .replace("v == n", "v == n % 4294967296"),
    );
    build(
        "swapped",
        &source
            .replace(
                "Err(n) => Err(n)",
                "Err(n) => if n == 7 { Ok(7) } else { Err(n) }",
            )
            .replace(
                "Ok(v) => false, Err(v) => v == n",
                "Ok(v) => n == 7 && v == 7, Err(v) => n != 7 && v == n",
            ),
    );
    let output = Command::new("node")
        .current_dir(dir.path())
        .args([
            "--input-type=module",
            "-e",
            include_str!("fixtures/web_tagged.mjs"),
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}
