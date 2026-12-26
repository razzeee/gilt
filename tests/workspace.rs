use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
};

#[test]
fn invalidation_stops_at_unchanged_signatures_and_recovers() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let set = |name| fs::write(root.join("a"), format!("fn {name}()->u64 {{ 1 }}")).unwrap();
    set("f");
    fs::write(root.join("b"), "fn g()->u64 { f() }").unwrap();
    fs::write(root.join("c"), "fn h()->u64 { g() }").unwrap();
    let manifest = root.join("modules.json");
    fs::write(
        &manifest,
        r#"[{"file":"a"},{"file":"b","imports":[0]},{"file":"c","imports":[1]}]"#,
    )
    .unwrap();
    let cmd = || {
        let mut c = Command::new(env!("CARGO_BIN_EXE_gilt"));
        c.arg("workspace").arg(&manifest);
        c
    };
    let mut child = cmd()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut check = |count, errors| {
        let row: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
        assert_eq!(row["checked"], json!(count));
        assert_eq!(row["errors"].as_object().unwrap().len(), errors);
        assert_eq!(row["typechecked"], errors == 0);
        assert_eq!(row["proved"], false);
    };
    check(3, 0);
    let input = child.stdin.as_mut().unwrap();
    fs::write(root.join("a"), "fn f()->u64 { 2 }").unwrap();
    writeln!(input, "[0,0]").unwrap();
    check(1, 0);
    set("renamed");
    writeln!(input, "[0]").unwrap();
    check(3, 2);
    set("f");
    writeln!(input, "[0]").unwrap();
    check(3, 0);
    writeln!(input, "[3]").unwrap();
    assert!(!child.wait().unwrap().success());
    for bad in [
        r#"[{"file":"a"},{"file":"./a"}]"#,
        r#"[{"file":"a","imports":[0]}]"#,
    ] {
        fs::write(&manifest, bad).unwrap();
        assert!(!cmd().output().unwrap().status.success());
    }
}
