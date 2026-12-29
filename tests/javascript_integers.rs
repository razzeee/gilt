use gilt::{engine, syntax, web};
use std::{fs, process::Command};

fn node(module: &str, script: &str) -> String {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("program.mjs"), module).unwrap();
    let result = Command::new("node")
        .current_dir(dir.path())
        .args(["--input-type=module", "-e", script])
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    String::from_utf8(result.stdout).unwrap()
}

#[test]
#[ignore = "requires Z3 and Node"]
fn published_module_exposes_truncation_shared_by_result_and_postcondition() {
    let dir = tempfile::tempdir().unwrap();
    let source = "fn wide(x:u32)->i64 ensures result == x; { convert<i64>(x) }
                  fn keep(x:u64)->u64 ensures result == x + 0; { x + 0 }
                  fn byte(x:u8)->u8 ensures result == x; { x }
                  fn flag(x:bool)->bool ensures result == x; { x }";
    fs::write(dir.path().join("policy.gilt"), source).unwrap();
    fs::write(
        dir.path().join("bindings.gilt"),
        "json decode = { rank: u8, id: u64, active: bool };",
    )
    .unwrap();
    let run = |args: &str| {
        let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir.path())
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    };
    run("baseline policy.gilt --out reviewed.json");
    run("build policy.gilt --baseline reviewed.json --target web --view bindings.gilt --out app");
    let module = fs::read_to_string(dir.path().join("app/program.mjs")).unwrap();
    let consumer = "
        import {byte,decode,flag,keep,wide} from './program.mjs';
        import assert from 'node:assert/strict';
        const hit = decode('{\"rank\":7,\"id\":\"9007199254740993\",\"active\":true}');
        assert.equal(byte(hit.rank),7);
        assert.equal(flag(hit.active),true);
        assert.equal(wide(4294967295),4294967295n);
        console.log(String(keep(hit.id)));
        console.log(String(keep(18446744073709551615n)));
    ";
    let expected = "9007199254740993\n18446744073709551615\n";
    assert_eq!(node(&module, consumer), expected);
    let faulty = module.replace("v_x + 0n", "BigInt.asUintN(32,v_x)");
    let actual = node(&faulty, consumer);
    assert_eq!(actual, "1\n4294967295\n");
    assert_ne!(actual, expected);
}

#[test]
#[ignore = "requires Node"]
fn javascript_checks_each_operation_and_keeps_contract_products_exact() {
    let mut program = syntax::parse(
        "fn product(x:u32,y:u32)->u32 { (x * y) - x }
         fn neg(x:i32)->i32 { -x }
         fn divide(x:i32,y:i32)->i32 { x / y }
         fn rem(x:i32,y:i32)->i32 { x % y }
         fn before(x:i32,y:i32)->bool { x < y }
         fn earlier(x:i64,y:i64)->bool { x < y }
         fn smaller(x:u64,y:u64)->bool { x < y }
         fn same(x:u64,y:u64)->bool { x == y }
         fn narrow(x:i64)->i8 { convert<i8>(x) }
         fn extend(x:i16)->i64 { convert<i64>(x) }
         fn exact(x:u32)->u64
            ensures result == x * x;
            { convert<u64>(x) * convert<u64>(x) }",
    )
    .unwrap();
    engine::typecheck(&mut program).unwrap();
    let module = web::emit_runtime(&program).unwrap();
    node(
        &module,
        r#"
        import * as p from './program.mjs';
        import assert from 'node:assert/strict';
        const max = 4294967295, min = -2147483648;
        assert.equal(p.product(max,1),0);
        for (const y of [2,max]) assert.throws(()=>p.product(max,y),RangeError);
        assert.throws(()=>p.neg(min),RangeError);
        assert.throws(()=>p.divide(min,-1),RangeError);
        assert.throws(()=>p.divide(1,0),RangeError);
        assert.equal(p.rem(min,-1),0);
        assert.equal(p.divide(-7,3),-2);
        assert.equal(p.rem(-7,3),-1);
        assert.equal(p.before(min,-1),true);
        assert.equal(p.before(0,-1),false);
        assert.equal(p.earlier(-9223372036854775808n,0n),true);
        assert.equal(p.earlier(-9007199254740993n,-9007199254740992n),true);
        const low = 9007199254740995n, high = 9007199254740996n;
        assert.equal(p.smaller(low,high),true);
        assert.equal(p.smaller(high,low),false);
        assert.equal(p.same(low,high),false);
        assert.equal(p.same(high,high),true);
        assert.equal(p.extend(-32768),-32768n);
        assert.equal(p.narrow(-128n),-128);
        for (const x of [-129n,128n]) assert.throws(()=>p.narrow(x),RangeError);
        assert.equal(p.exact(max),18446744065119617025n);
        "#,
    );
}

#[test]
#[ignore = "requires Node"]
fn javascript_checks_integer_arguments_before_conversion() {
    let source = "
        fn byte(x:u8)->u8 { x }
        fn signed(x:i8)->i8 { x }
        fn short(x:i16)->i16 { x }
        fn count(x:u16)->u16 { x }
        fn index(x:i32)->i32 { x }
        fn size(x:u32)->u32 { x }
        fn delta(x:i64)->i64 { x }
        fn total(x:u64)->u64 { x }
        fn mixed(x:Result<i16,u64>)->Result<i16,u64> { x }
    ";
    let mut program = syntax::parse(source).unwrap();
    engine::typecheck(&mut program).unwrap();
    for emit in [web::emit, web::emit_runtime] {
        node(
            &emit(&program).unwrap(),
            r#"
            import * as p from './program.mjs';
            import assert from 'node:assert/strict';
            for (const [f,min,max] of [
                [p.byte,0,255], [p.signed,-128,127], [p.short,-32768,32767],
                [p.count,0,65535], [p.index,-2147483648,2147483647], [p.size,0,4294967295]
            ]) {
                for (const x of [min,0,max]) assert.equal(f(x),x);
                for (const x of [min-1,max+1,1n,0.5,NaN,Infinity,'0',true,null,{}])
                    assert.throws(()=>f(x),TypeError);
            }
            for (const [f,min,max] of [
                [p.delta,-9223372036854775808n,9223372036854775807n],
                [p.total,0n,18446744073709551615n]
            ]) {
                for (const x of [min,9007199254740993n,max]) assert.equal(f(x),x);
                for (const x of [min-1n,max+1n,1,1.5,Number(max),'0'])
                    assert.throws(()=>f(x),TypeError);
            }
            for (const x of [[0,-32768],[1,18446744073709551615n]])
                assert.deepEqual(p.mixed(x),x);
            for (const x of [[0,-32769],[0,1n],[1,1],[1,-1n]])
                assert.throws(()=>p.mixed(x),TypeError);
            "#,
        );
    }
}
