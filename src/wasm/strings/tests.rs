use std::{fs, process::Command};

#[test]
fn string_modules_reject_reserved_exports() {
    for name in ["memory", "gilt_release"] {
        let mut program =
            gilt::syntax::parse(&format!("fn {name}(s: string) -> string {{ s }}")).unwrap();
        gilt::engine::typecheck(&mut program).unwrap();
        let error = super::super::emit_runtime(&program).unwrap_err();
        assert_eq!(error, format!("Wasm string export reserves `{name}`"));
        let mut plain = gilt::syntax::parse(&format!("fn {name}() -> bool {{ true }}")).unwrap();
        gilt::engine::typecheck(&mut plain).unwrap();
        super::super::emit_runtime(&plain).unwrap();
    }
}

#[test]
fn runtime_strings_check_offsets_and_allocation_before_publishing_results() {
    let mut program = gilt::syntax::parse(
        "fn cut(s: string, start: u64, n: u64) -> string { s.slice(start, n) }
         fn same(a: string, b: string) -> bool { a == b }
         fn join(a: string, b: string) -> string { a + b }
         fn copy(a: string, n: u64) -> string { cut(join(a, a), 0, n) }
         fn carrier(x: i8, s: string, y: u64) -> u64 { if x < 0 { y } else { s.scalar_count } }",
    )
    .unwrap();
    gilt::engine::typecheck(&mut program).unwrap();
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("out")).unwrap();
    fs::write(
        dir.path().join("out/program.wasm"),
        super::super::emit_runtime(&program).unwrap(),
    )
    .unwrap();
    assert!(
        Command::new("node")
            .current_dir(dir.path())
            .args([
                "-e",
                include_str!("../../../tests/fixtures/wasm_strings_runtime.cjs")
            ])
            .status()
            .unwrap()
            .success()
    );
}
