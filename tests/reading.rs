#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

#[test]
#[ignore = "requires Z3, GCC, libcurl, Python 3, Node and prlimit"]
fn native_reading_preserves_the_last_report_on_failure() {
    let result = std::process::Command::new("python3")
        .args(["-I", "tests/reading.py"])
        .env("GILT", env!("CARGO_BIN_EXE_gilt"))
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
}
