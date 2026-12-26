#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::{fs, process::Command};

#[test]
fn unsupported_precondition_identifies_its_expression() {
    let source = "fn enabled(x: bool) -> bool requires x; { x }";
    let mut program = gilt::syntax::parse(source).unwrap();
    gilt::engine::validate(&mut program).unwrap();
    let error = gilt::runtime::direct(&program).unwrap_err();
    assert_eq!(
        error,
        "direct: unsupported requires clause in enabled at bytes 37..38"
    );
}

#[test]
#[ignore = "requires Z3"]
fn verified_nested_calls_preserve_arguments_and_entry_order() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let source = dir.join("calls.gilt");
    let baseline = dir.join("contracts.json");
    let out = dir.join("app");
    let reviewed = "
        fn second(a: u8, b: u8) -> u8 requires b > 0; ensures result == b; { b }
        fn first(x: u8, y: u8) -> u8 ensures result == x; { x }
        fn nested(x: u8, y: u8, z: u8) -> u8 ensures result == y; {
            first(first(y, x), second(z, 1))
        }
        fn flag(value: bool, extra: u8) -> bool ensures result == value; { value }
        fn forward(x: u8, b: bool) -> bool ensures result == b; {
            flag(b, first(x, 255))
        }";
    fs::write(
        &baseline,
        serde_json::to_vec(&gilt::baseline::snapshot(
            &gilt::syntax::parse(reviewed).unwrap(),
        ))
        .unwrap(),
    )
    .unwrap();
    let build = |text: &str| {
        fs::write(&source, text).unwrap();
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .arg("build")
            .arg(&source)
            .arg("--baseline")
            .arg(&baseline)
            .args(["--backend", "direct", "--out"])
            .arg(&out)
            .output()
            .unwrap()
    };
    let failed = build(&reviewed.replace("second(z, 1)", "second(z, x)"));
    assert!(!failed.status.success());
    assert!(!out.exists());
    let report: serde_json::Value = serde_json::from_slice(&failed.stdout).unwrap();
    assert_eq!(report["diagnostics"][0]["code"], "precondition", "{report}");
    assert_eq!(
        report["diagnostics"][0]["counterexample"]["x"], 0,
        "{report}"
    );
    let built = build(reviewed);
    assert!(built.status.success(), "{built:?}");
    let report: serde_json::Value = serde_json::from_slice(&built.stdout).unwrap();
    assert_eq!(
        report["native_entry_order"],
        serde_json::json!(["second", "first", "nested", "flag", "forward"])
    );
    let run = |input: &str| {
        let path = dir.join("input");
        fs::write(&path, input).unwrap();
        Command::new(out.join("program"))
            .stdin(fs::File::open(path).unwrap())
            .output()
            .unwrap()
    };
    let result = run("0 9 255\n1 0 42\n2 3 17 8\n2 255 0 99\n4 255 1\n3 0 88");
    assert!(result.status.success());
    assert_eq!(result.stdout, b"255\n0\n17\n0\n1\n0\n");
    for bad in ["5", "2 1 2", "1 256 0", "0 1 0", "4 0 2"] {
        assert_eq!(run(bad).status.code(), Some(4), "{bad}");
    }
}
