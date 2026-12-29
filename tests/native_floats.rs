use gilt::{engine, native, syntax};
mod review;
use serde_json::{Value, json};
use std::{fs, process::Command};

#[test]
#[ignore = "requires Linux x86-64 and GCC"]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn shared_library_rounds_products_before_subtraction() {
    let mut program = syntax::parse(
        "fn single(x: f32, y: f32) -> f32 { x * y - 1.0 }
         fn double(x: f64, y: f64) -> f64 { x * y - 1.0 }
         fn half(x: f64) -> f64 { x / 2.0 }
         fn quotient(x: f32, y: f32) -> f32 { x / y }",
    )
    .unwrap();
    engine::validate(&mut program).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let (source, header) = native::emit_library(&program).unwrap();
    let c = dir.join("program.c");
    fs::write(&c, source).unwrap();
    fs::write(dir.join("program.h"), header).unwrap();
    fs::write(dir.join("caller.c"), include_str!("native_floats.c")).unwrap();
    native::compile_library(&c, &dir.join("libprogram.so"), &dir.join("log")).unwrap();
    for args in [
        &["-L.", "-lprogram", "-Wl,-rpath,$ORIGIN"][..],
        &["-O3", "-march=native", "-ffp-contract=fast", "program.c"],
    ] {
        assert!(
            Command::new("gcc")
                .current_dir(dir)
                .args(["-std=c11", "caller.c"])
                .args(args)
                .args(["-o", "caller"])
                .status()
                .unwrap()
                .success()
        );
        assert!(Command::new(dir.join("caller")).status().unwrap().success());
    }
}

#[test]
#[ignore = "requires GCC"]
fn runner_preserves_bits_and_classifies_nan() {
    let mut program = syntax::parse(
        "fn id(x: f32) -> f32 { x }
         fn neg(x: f64) -> f64 { -x }
         fn div(x: f32, y: f32) -> f32 { id(x / y) }
         fn missing(x: f64) -> bool { x.is_nan && x != x }
         fn infinite(x: f32) -> bool { x.is_infinite }
         fn cancel(x: f64) -> f64 { x + 1.0 - x }
         fn rounded() -> f32 { 1.000000059604644775390626 }",
    )
    .unwrap();
    engine::validate(&mut program).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let c = dir.join("runner.c");
    let bin = dir.join("runner");
    fs::write(&c, native::emit(&program).unwrap()).unwrap();
    native::compile(&c, &bin, &dir.join("log")).unwrap();
    let run = |input: &str| {
        let path = dir.join("input");
        fs::write(&path, input).unwrap();
        Command::new(&bin)
            .stdin(fs::File::open(path).unwrap())
            .output()
            .unwrap()
    };
    let call = |input: &str| -> Value {
        let result = run(input);
        assert!(result.status.success(), "{input}: {result:?}");
        serde_json::from_slice(&result.stdout).unwrap()
    };
    let single = |bits: &str| json!({"type":"f32","bits":bits});
    let double = |bits: &str| json!({"type":"f64","bits":bits});
    for bits in ["0x80000000", "0x00000001", "0x7f800000", "0xff800000"] {
        let input = single(bits);
        assert_eq!(call(&format!("0 {input}")), input);
    }
    let zero = single("0x00000000");
    let one = single("0x3f800000");
    let negative = single("0x80000000");
    let infinity = call(&format!("2 {one} {negative}"));
    assert_eq!(infinity, single("0xff800000"));
    assert_eq!(call(&format!("4 {infinity}")), 1);
    let nan = call(&format!("2 {zero} {zero}"));
    assert_eq!(nan["type"], "f32");
    let bits = u32::from_str_radix(&nan["bits"].as_str().unwrap()[2..], 16).unwrap();
    assert!(f32::from_bits(bits).is_nan());
    assert_eq!(call(&format!("4 {nan}")), 0);
    let missing = double("0x7ff8000000000034");
    assert_eq!(call(&format!("3 {missing}")), 1);
    let negative = double("0x8000000000000000");
    let positive = call(&format!("1 {negative}"));
    assert_eq!(positive, double("0x0000000000000000"));
    assert_eq!(call(&format!("1 {positive}")), negative);
    let threshold = double("0x4340000000000000");
    assert_eq!(call(&format!("5 {threshold}")), positive);
    assert_eq!(call("6"), single("0x3f800001"));
    for bad in ["NaN", "Infinity", "0", ""] {
        assert_eq!(run(&format!("0 {bad}")).status.code(), Some(4));
    }
    for bad in [single("0x0000000"), single("0x100000000"), threshold] {
        assert_eq!(run(&format!("0 {bad}")).status.code(), Some(4));
    }
}

#[test]
#[ignore = "requires GCC and Z3"]
fn reviewed_thresholds_round_before_comparing() {
    let temp = tempfile::tempdir().unwrap();
    for (fixture, ty, halfway, adjacent, infinity) in [
        ("threshold", "f32", "4b800000", "4b800001", "7f800000"),
        (
            "threshold64",
            "f64",
            "4340000000000000",
            "4340000000000001",
            "7ff0000000000000",
        ),
    ] {
        let file = format!("tests/fixtures/{fixture}.gilt");
        let out = temp.path().join(ty);
        let bound = if ty == "f32" {
            "16777216.0"
        } else {
            "9007199254740992.0"
        };
        review::write(
            temp.path(),
            &format!(
                "fn crosses(x:{ty})->bool
            ensures result == (x.is_finite && x > {bound}); {{ false }}"
            ),
        );
        let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .args(["build", &file, "--baseline"])
            .arg(temp.path().join("reviewed.json"))
            .args(["--backend", "c", "--out"])
            .arg(&out)
            .output()
            .unwrap();
        assert!(build.status.success(), "{build:?}");
        let input = [halfway, adjacent, infinity]
            .map(|bits| format!(r#"0 {{"type":"{ty}","bits":"0x{bits}"}}"#))
            .join("\n");
        let path = temp.path().join("input");
        fs::write(&path, input).unwrap();
        let result = Command::new(out.join("program"))
            .stdin(fs::File::open(path).unwrap())
            .output()
            .unwrap();
        assert!(result.status.success());
        assert_eq!(result.stdout, b"0\n1\n0\n");
    }
}
