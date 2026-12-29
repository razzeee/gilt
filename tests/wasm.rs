use std::{fs, process::Command};

#[test]
fn wasm_integer_carriers_preserve_declared_ranges() {
    let d = tempfile::tempdir().unwrap();
    let source = include_str!("fixtures/wasm_integers.gilt");
    fs::write(d.path().join("input.gilt"), source).unwrap();
    fs::write(d.path().join("reviewed.gilt"), source).unwrap();
    let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(d.path())
        .args(
            "build input.gilt --baseline reviewed.gilt --target wasm --out out".split_whitespace(),
        )
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    assert!(
        Command::new("node")
            .current_dir(d.path())
            .args(["-e", include_str!("fixtures/wasm_integers.cjs")])
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn wasm_exports_checked_scalar_functions() {
    let d = tempfile::tempdir().unwrap();
    let src = "fn same(a:u8,b:u8)->bool { a == b }
fn valid(a:u8,b:u8)->bool { !same(a,b) && (b != 0 && a / b > 0) }
fn cap(n:u64)->u64 { if n >= 18446744073709551614 { 18446744073709551615 } else { n + 1 } }
fn rem(n:u64)->u64 { n % 128 }
fn pred(n:u64)->u64 { if n == 0 { 0 } else { n - 1 } }
fn small(n:u8)->u8 { if n < 128 { n * 2 } else { 255 } }";
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(d.path())
            .args(args)
            .output()
            .unwrap()
    };
    let build = [
        "build",
        "a.gilt",
        "--baseline",
        "base",
        "--target",
        "wasm",
        "--out",
        "out",
    ];
    fs::write(d.path().join("a.gilt"), src).unwrap();
    assert!(
        run(&["baseline", "a.gilt", "--out", "base"])
            .status
            .success()
    );
    let r = run(&build);
    assert!(r.status.success(), "{r:?}");
    let check = r#"
const a=require('node:assert/strict');
const p=new WebAssembly.Instance(new WebAssembly.Module(require('fs').readFileSync('out/program.wasm'))).exports;
for(let i=0;i<256;i++){
 a.equal(p.small(i),Math.min(255,i*2));
 for(let j=0;j<256;j++)a.equal(p.valid(i,j),+(i>j&&j!==0));
}
for(const i of [-1,256])a.throws(()=>p.same(i,1),WebAssembly.RuntimeError);
const max=(1n<<64n)-1n;
for(const n of [0n,1n,127n,128n,1n<<63n,max-1n,max]){
 a.equal(BigInt.asUintN(64,p.cap(n)),n===max?n:n+1n);
 a.equal(p.rem(n),n%128n);
 a.equal(BigInt.asUintN(64,p.pred(n)),n===0n?0n:n-1n);
}"#;
    assert!(
        Command::new("node")
            .current_dir(d.path())
            .args(["-e", check])
            .status()
            .unwrap()
            .success()
    );
    fs::remove_dir_all(d.path().join("out")).unwrap();
    fs::write(d.path().join("a.gilt"), src.replace("n < 128", "n <= 128")).unwrap();
    assert!(!run(&build).status.success());
    assert!(!d.path().join("out").exists());
}
