use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
};

#[test]
fn integer_provider_edits_recheck_stale_callers_and_restore_clean_results() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let manifest = root.join("modules.json");
    fs::write(
        &manifest,
        r#"[{"file":"a.gilt"},{"file":"b.gilt","imports":[0]},{"file":"c.gilt","imports":[1]}]"#,
    )
    .unwrap();
    fs::write(root.join("b.gilt"), "fn read()->i16 { value() }").unwrap();
    fs::write(
        root.join("c.gilt"),
        "fn use_read()->i32 { convert<i32>(read()) }",
    )
    .unwrap();
    let write = |ty| fs::write(root.join("a.gilt"), format!("fn value()->{ty} {{ 7 }}")).unwrap();
    let command = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_gilt"));
        cmd.arg("workspace").arg(&manifest);
        cmd
    };
    write("i16");
    let mut child = command()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let initial: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
    assert_eq!(
        initial,
        json!({"checked":3,"errors":{},"typechecked":true,"proved":false})
    );
    for (ty, checked, valid) in [
        ("int16", 1, true),
        ("u16", 3, false),
        ("i16", 3, true),
        ("i32", 3, false),
        ("i16", 3, true),
    ] {
        write(ty);
        writeln!(child.stdin.as_mut().unwrap(), "[0]").unwrap();
        let row: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
        let clean = command().output().unwrap();
        assert_eq!(clean.status.success(), valid);
        assert_eq!(row["checked"], checked);
        assert_eq!(row["typechecked"], valid);
        if !valid {
            assert!(row["errors"]["1"].as_str().unwrap().contains(ty));
            assert_eq!(row["errors"]["2"], "dependency failed");
        }
        let fresh: Value = serde_json::from_slice(&clean.stdout).unwrap();
        for field in ["errors", "typechecked", "proved"] {
            assert_eq!(row[field], fresh[field]);
        }
    }
    assert!(child.wait().unwrap().success());
}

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
