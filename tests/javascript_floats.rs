use gilt::{engine, syntax, web};
use std::{fs, path::Path, process::Command};

fn node(dir: &Path, script: &str) {
    let output = Command::new("node")
        .current_dir(dir)
        .args(["--input-type=module", "-e", script])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}

fn module(source: &str) -> String {
    let mut program = syntax::parse(source).unwrap();
    engine::typecheck(&mut program).unwrap();
    web::emit_runtime(&program).unwrap()
}

#[test]
fn wider_conversions_and_float_contract_conversions_block_javascript() {
    for source in [
        "fn read(x:f32)->u16 { convert<u16>(x) }",
        "fn read(x:f64)->f32 { convert<f32>(x) }",
        "fn read(x:f32)->bool ensures result == (convert<u8>(x) == 1); { true }",
    ] {
        let mut program = syntax::parse(source).unwrap();
        engine::typecheck(&mut program).unwrap();
        let diagnostic = web::emit(&program).unwrap_err();
        assert_eq!(diagnostic.code, "unsupported");
        assert!(source[diagnostic.start..diagnostic.end].starts_with("convert"));
    }
}

#[test]
#[ignore = "requires Node"]
fn unsupported_rounding_stops_module_loading() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("program.mjs"),
        module("fn read(x: f32) -> f32 { x }"),
    )
    .unwrap();
    node(
        dir.path(),
        r#"
        import assert from 'node:assert/strict';
        const round = Math.fround;
        const broken = [undefined, x => x, x => round(x) || 0,
            x => x === 0 ? 0 : round(x),
            x => Math.abs(x) < 2**-126 ? 0 : round(x),
            x => x === 1/3 ? x : round(x)];
        for (const [i,f] of broken.entries()) {
            Math.fround = f;
            await assert.rejects(import(`./program.mjs?${i}`), /unsupported binary32 rounding/);
        }
        "#,
    );
}

#[test]
#[ignore = "requires Node and Z3"]
fn verified_web_module_guards_byte_conversions() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("readings.gilt"),
        include_str!("fixtures/guarded_readings.gilt"),
    )
    .unwrap();
    let gilt = |args: &str| {
        let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir.path())
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        output.stdout
    };
    gilt("baseline readings.gilt --out reviewed.json");
    let build = gilt("build readings.gilt --baseline reviewed.json --target web --out app");
    let report: serde_json::Value = serde_json::from_slice(&build).unwrap();
    let app = dir.path().join("app");
    let saved: serde_json::Value =
        serde_json::from_slice(&fs::read(app.join("build.json")).unwrap()).unwrap();
    assert_eq!(report, saved);
    assert_eq!(report["source_proof"]["status"], "passed", "{report}");
    let artifacts = report["artifacts"].as_array().unwrap();
    assert_eq!(artifacts.len(), 1);
    assert_eq!(artifacts[0]["target"], "web");
    assert_eq!(artifacts[0]["backend"], "javascript");
    assert_eq!(artifacts[0]["path"], "program.mjs");
    node(&app, include_str!("fixtures/guarded_readings.mjs"));
}

#[test]
#[ignore = "requires Node and Z3"]
fn published_threshold_rounds_in_the_body_and_contract() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("threshold.gilt"),
        "fn crosses(x: f32) -> bool
            ensures result == (x.is_finite && x + 1.0 > 16777216.0);
            { x.is_finite && x + 1.0 > 16777216.0 }",
    )
    .unwrap();
    for args in [
        "baseline threshold.gilt --out reviewed.json",
        "build threshold.gilt --baseline reviewed.json --target web --out app",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir.path())
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }
    node(
        dir.path(),
        r#"
        import {crosses} from './app/program.mjs';
        import assert from 'node:assert/strict';
        assert.equal(crosses(16777216),false);
        assert.equal(crosses(16777218),true);
        assert.equal(crosses(Infinity),false);
        "#,
    );
    let path = dir.path().join("app/program.mjs");
    let faulty = fs::read_to_string(&path)
        .unwrap()
        .replace("round32(v_x + 1.0)", "(v_x + 1.0)");
    fs::write(path, faulty).unwrap();
    node(
        dir.path(),
        "import {crosses} from './app/program.mjs';
         import assert from 'node:assert/strict';
         assert.equal(crosses(16777216),true);",
    );
}

#[test]
#[ignore = "requires Node"]
fn javascript_preserves_ieee_results_and_json_bits() {
    let dir = tempfile::tempdir().unwrap();
    let source = "
        fn div32(x:f32,y:f32)->f32 { x / y }
        fn div64(x:f64,y:f64)->f64 { x / y }
        fn neg32(x:f32)->f32 { -x }
        fn neg64(x:f64)->f64 { -x }
        fn delta32(x:f32)->f32 { (x + 1.0) - x }
        fn delta64(x:f64)->f64 { (x + 1.0) - x }
        fn diff(x:f32)->f32 { (x - 1.0) - x }
        fn product(x:f32,y:f32)->f32 { x * y - 1.0 }
        fn rounded(x:f32,y:f32)->bool { x / y == 0.3333333432674408 }
        fn literal()->f32 { 1.000000059604644775390626 }
        fn missing(x:f32)->bool { x.is_nan && x != x }
        fn infinite(x:f64)->bool { x.is_infinite && !x.is_finite }
        fn reciprocal(x:f32)->f32 requires x.is_finite; { div32(1.0,x) }
        fn widen(x:u32)->u64 { convert<u64>(x) }";
    fs::write(dir.path().join("program.mjs"), module(source)).unwrap();
    node(
        dir.path(),
        r#"
        import * as p from './program.mjs';
        import assert from 'node:assert/strict';
        const view = new DataView(new ArrayBuffer(8));
        function encode(type, x) {
            const single = type === 'f32';
            if (single) view.setFloat32(0,x);
            else view.setFloat64(0,x);
            const bits = single ? view.getUint32(0) : view.getBigUint64(0);
            return {type,bits:'0x'+bits.toString(16).padStart(single ? 8 : 16,'0')};
        }
        function decode({type,bits}) {
            if (type === 'f32') {
                view.setUint32(0,Number(bits));
                return view.getFloat32(0);
            }
            view.setBigUint64(0,BigInt(bits));
            return view.getFloat64(0);
        }
        for (const [type,value,bits] of [
            ['f32',p.div32(1,3),'0x3eaaaaab'],
            ['f64',p.div64(1,3),'0x3fd5555555555555'],
            ['f32',p.div32(1,1-2**-24),'0x3f800001'],
            ['f64',p.div64(1,1-2**-53),'0x3ff0000000000001'],
            ['f32',p.div32(2**-126,2),'0x00400000'],
            ['f64',p.div64(2**-1022,2),'0x0008000000000000'],
            ['f32',p.div32(3*2**-149,2),'0x00000002'],
            ['f64',p.div64(3*2**-1074,2),'0x0000000000000002'],
            ['f32',p.div32(-(2**-149),2),'0x80000000'],
            ['f32',p.div32(0,-1),'0x80000000'],
            ['f64',p.div64(-Number.MIN_VALUE,2),'0x8000000000000000'],
            ['f32',p.neg32(0),'0x80000000'],
            ['f64',p.neg64(0),'0x8000000000000000'],
            ['f32',p.reciprocal(-0),'0xff800000'],
            ['f64',p.div64(1,-0),'0xfff0000000000000'],
            ['f32',p.div32(2**127,0.5),'0x7f800000'],
            ['f64',p.div64(Number.MAX_VALUE,0.5),'0x7ff0000000000000'],
            ['f32',p.literal(),'0x3f800001'],
            ['f32',p.delta32(2**24),'0x00000000'],
            ['f64',p.delta64(2**24),'0x3ff0000000000000'],
            ['f64',p.delta64(2**53),'0x0000000000000000'],
            ['f32',p.diff(2**26),'0x00000000'],
            ['f32',p.product(1+2**-23,1-2**-23),'0x00000000']
        ]) {
            const wire = JSON.parse(JSON.stringify(encode(type,value)));
            assert.deepEqual(wire,{type,bits});
            assert.equal(value,decode(wire));
        }
        for (const [type,divide] of [['f32',p.div32],['f64',p.div64]]) {
            const nan = divide(0,0);
            assert(Number.isNaN(nan));
            assert(Number.isNaN(decode(JSON.parse(JSON.stringify(encode(type,nan))))));
            for (const x of ['0',null,1n,{},false]) assert.throws(()=>divide(x,1),TypeError);
        }
        assert.equal(p.rounded(1,3),true);
        assert.equal(p.missing(NaN),true);
        assert.equal(p.infinite(-Infinity),true);
        assert.equal(p.infinite(NaN),false);
        assert.throws(()=>p.reciprocal(Infinity),/precondition/);
        assert.throws(()=>p.neg32(16777217),TypeError);
        assert.equal(p.widen(4294967295),4294967295n);
        "#,
    );
}
