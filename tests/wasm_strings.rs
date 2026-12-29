use std::{fs, process::Command};
#[path = "review/build.rs"]
mod publication;

#[test]
fn wasm_host_owns_utf8_results_until_release() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("labels.gilt"),
        include_str!("fixtures/wasm_strings.gilt"),
    )
    .unwrap();
    publication::build(
        dir.path(),
        r#"
        fn label(s:string)->string { "" }
        fn scalars(s:string)->u64 { 0 }
        fn size(s:string)->u64 { 0 }
        fn last(s:string)->string { "" }
        fn terminal(s:string)->string { "" }
        fn greeting()->string { "" }"#,
        "labels.gilt --target wasm --out out",
    );
    assert!(
        Command::new("node")
            .current_dir(dir.path())
            .args(["-e", include_str!("fixtures/wasm_strings.cjs")])
            .status()
            .unwrap()
            .success()
    );
}
