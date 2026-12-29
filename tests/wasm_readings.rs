use std::{fs, process::Command};
#[path = "review/build.rs"]
mod publication;

#[test]
fn wasm_rounds_before_deciding_whether_a_reading_crosses_the_threshold() {
    let dir = tempfile::tempdir().unwrap();
    let source = include_str!("fixtures/wasm_readings.gilt");
    fs::write(dir.path().join("input.gilt"), source).unwrap();
    publication::build(dir.path(), "
        fn increment32(x:f32)->f32 { x }
        fn increment64(x:f64)->f64 { x }
        fn crosses32(x:f32)->bool ensures result == (x.is_finite && x > 16777216.0); { false }
        fn crosses64(x:f64)->bool ensures result == (x.is_finite && x > 9007199254740992.0); { false }
        fn ratio32(x:f32,y:f32)->f32 { x }
        fn ratio64(x:f64,y:f64)->f64 { x }
        fn negate32(x:f32)->f32 { x }
        fn negate64(x:f64)->f64 { x }
        fn residual32(x:f32,y:f32)->f32 { x }
        fn residual64(x:f64,y:f64)->f64 { x }
        fn infinite32(x:f32)->bool { false }
        fn infinite64(x:f64)->bool { false }
        fn missing32(x:f32)->bool { false }
        fn missing64(x:f64)->bool { false }",
        "input.gilt --target wasm --out out");
    assert!(
        Command::new("node")
            .current_dir(dir.path())
            .args(["-e", include_str!("fixtures/wasm_readings.cjs")])
            .status()
            .unwrap()
            .success()
    );
}
