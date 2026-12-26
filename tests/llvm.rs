use std::{fs, path::Path, process::Command};

fn build(dir: &Path, body: &str) -> std::process::Output {
    let source = |body: &str| format!("fn select(x: u8) -> u8 ensures result <= 255; {{ {body} }}");
    fs::write(dir.join("select.gilt"), source("x")).unwrap();
    let gilt = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap()
    };
    let baseline = gilt(&["baseline", "select.gilt", "--out", "trusted.json"]);
    assert!(baseline.status.success(), "{baseline:?}");
    fs::write(dir.join("select.gilt"), source(body)).unwrap();
    gilt(&[
        "build",
        "select.gilt",
        "--baseline",
        "trusted.json",
        "--backend",
        "llvm",
        "--out",
        "app",
    ])
}

fn compile(dir: &Path, level: &str) {
    let output = Command::new("clang")
        .current_dir(dir)
        .args([&format!("-{level}"), "program.ll", "-o", level])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}

fn run(dir: &Path, binary: &str, input: &str) -> std::process::Output {
    let path = dir.join("input");
    fs::write(&path, input).unwrap();
    Command::new(dir.join(binary))
        .stdin(fs::File::open(path).unwrap())
        .output()
        .unwrap()
}

#[test]
#[ignore = "requires Z3 and Clang"]
fn only_the_selected_branch_runs_at_both_optimization_levels() {
    let temp = tempfile::tempdir().unwrap();
    let result = build(
        temp.path(),
        "if x < 128 { x * 2 + 1 } else { 255 / (x - 127) }",
    );
    assert!(result.status.success(), "{result:?}");
    let dir = temp.path().join("app");
    compile(&dir, "O0");
    for binary in ["O0", "program"] {
        let output = run(&dir, binary, "0 0\n0 126\n0 127\n0 128\n0 129\n0 255\n");
        assert!(output.status.success(), "{binary}: {output:?}");
        assert_eq!(output.stdout, b"1\n253\n255\n255\n127\n1\n", "{binary}");
    }
}

#[test]
#[ignore = "requires Z3 and Clang"]
fn checked_intermediates_trap_at_both_optimization_levels() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let body = "if x == 255 { (x + 1) - 1 }
        else { if x == 0 { (x - 1) + 1 }
        else { if x == 128 { (x * 2) / 2 }
        else { if x == 1 { 0 / (x - 1) }
        else { if x == 2 { 0 % (x - 2) }
        else { x } } } } }";
    let result = build(dir, body);
    assert_eq!(result.status.code(), Some(1), "{result:?}");
    assert!(String::from_utf8_lossy(&result.stdout).contains("arithmetic"));
    assert!(!dir.join("app").exists());
    let source = fs::read_to_string(dir.join("select.gilt")).unwrap();
    let mut program = gilt::syntax::parse(&source).unwrap();
    gilt::engine::validate(&mut program).unwrap();
    fs::write(dir.join("program.ll"), gilt::llvm::emit(&program).unwrap()).unwrap();
    for level in ["O0", "O2"] {
        compile(dir, level);
        for x in [0, 1, 2, 128, 255] {
            let output = run(dir, level, &format!("0 254\n0 {x}\n"));
            assert_eq!(output.status.code(), Some(3), "{level} {x}: {output:?}");
            assert_eq!(output.stdout, b"254\n", "{level} {x}");
        }
    }
}

#[test]
#[ignore = "requires Z3 and Clang"]
fn unsupported_condition_names_the_operator_before_publication() {
    let temp = tempfile::tempdir().unwrap();
    let result = build(temp.path(), "if x > 0 && x < 255 { x + 1 } else { x }");
    assert_eq!(result.status.code(), Some(2), "{result:?}");
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("llvm: unsupported operator `&&`"),
        "{result:?}"
    );
    assert!(!temp.path().join("app").exists());
}

#[test]
fn missing_clang_stops_the_llvm_build() {
    let temp = tempfile::tempdir().unwrap();
    let build = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(temp.path())
            .env("PATH", temp.path())
            .arg("build")
            .args(args)
            .output()
            .unwrap()
    };
    let result = build(&[
        "input.gilt",
        "--backend",
        "llvm",
        "--baseline",
        "trusted.json",
        "--out",
        "app",
    ]);
    assert_eq!(result.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("native llvm: missing clang"),
        "{result:?}"
    );
    assert!(!temp.path().join("app").exists());
    let list = build(&["--list-targets"]);
    assert!(String::from_utf8_lossy(&list.stdout).contains("native exe llvm missing clang"));
}

#[test]
#[ignore = "requires Z3 and Clang"]
fn optimized_byte_function_matches_every_input() {
    let temp = tempfile::tempdir().unwrap();
    let gilt = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_gilt"));
        command.current_dir(temp.path());
        command
    };
    fs::write(
        temp.path().join("scale.gilt"),
        "fn scale(x: u8) -> u8 ensures result <= 251; { 251 - (x % 126) * 2 }",
    )
    .unwrap();
    let baseline = gilt()
        .args(["baseline", "scale.gilt", "--out", "trusted.json"])
        .output()
        .unwrap();
    assert!(baseline.status.success(), "{baseline:?}");
    let build = gilt()
        .args([
            "build",
            "scale.gilt",
            "--baseline",
            "trusted.json",
            "--backend",
            "llvm",
            "--out",
            "app",
        ])
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    let report: serde_json::Value = serde_json::from_slice(&build.stdout).unwrap();
    assert_eq!(report["artifacts"][0]["backend"], "llvm");
    assert_eq!(report["artifacts"][0]["execution"], "not-run");
    let input: String = (0..256).map(|x| format!("0 {x}\n")).collect();
    let output = run(temp.path(), "app/program", &input);
    assert!(output.status.success());
    let expected: String = (0..=125)
        .rev()
        .cycle()
        .take(256)
        .map(|x| format!("{}\n", 2 * x + 1))
        .collect();
    assert_eq!(output.stdout, expected.as_bytes());
    for bad in ["0 256", "0", "1 0", "0 -1"] {
        assert_eq!(run(temp.path(), "app/program", bad).status.code(), Some(4));
    }
}
