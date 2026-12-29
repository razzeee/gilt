use std::{fs, process::Command};
#[path = "review/build.rs"]
mod publication;

#[test]
fn runtime_modules_check_signed_division_and_remainder() {
    let d = tempfile::tempdir().unwrap();
    fs::write(
        d.path().join("input.gilt"),
        "fn quotient(x:i64,y:i64)->i64 { x / y }
         fn remainder(x:i64,y:i64)->i64 { x % y }",
    )
    .unwrap();
    let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(d.path())
        .args(["runtime", "input.gilt", "--emit", "module", "--out", "out"])
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    let host = r#"
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import * as js from './out/program.mjs';
const {instance} = await WebAssembly.instantiate(readFileSync('out/program.wasm'));
const min = -(1n << 63n);
for (const [p, trap] of [[js, RangeError], [instance.exports, WebAssembly.RuntimeError]]) {
    for (const x of [min, min + 1n, -7n, 7n, -min - 1n]) {
        for (const y of [-3n, -1n, 1n, 3n]) {
            if (x === min && y === -1n) assert.throws(() => p.quotient(x, y), trap);
            else assert.equal(p.quotient(x, y), x / y);
            assert.equal(p.remainder(x, y), x % y);
        }
        assert.throws(() => p.quotient(x, 0n), trap);
        assert.throws(() => p.remainder(x, 0n), trap);
    }
}
"#;
    assert!(
        Command::new("node")
            .current_dir(d.path())
            .args(["--input-type=module", "-e", host])
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn wasm_integer_carriers_preserve_declared_ranges() {
    let d = tempfile::tempdir().unwrap();
    let source = include_str!("fixtures/wasm_integers.gilt");
    fs::write(d.path().join("input.gilt"), source).unwrap();
    publication::build(
        d.path(),
        "
        fn widen(x:u32)->u64 { 0 }
        fn high(x:u32)->bool { false }
        fn maximum()->u32 { 0 }
        fn signed(x:i32)->i64 { 0 }
        fn byte(x:i8)->i8 { 0 }
        fn word(x:i16)->i16 { 0 }
        fn narrow(x:u16)->i8 { 0 }
        fn reflect(x:i64)->i64 { 0 }
        fn unsigned(x:u64)->u64 { 0 }
        fn mixed(x:Result<i8,u64>)->Result<i8,u64> { x }",
        "input.gilt --target wasm --out out",
    );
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
