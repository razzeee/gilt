use std::{fs, process::Command};

fn build(dir: &std::path::Path, source: &str, out: &str) -> std::process::Output {
    fs::write(dir.join("app.gilt"), source).unwrap();
    Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir)
        .args(["runtime", "app.gilt", "--emit", "module", "--out", out])
        .output()
        .unwrap()
}

#[test]
fn generic_functions_do_not_publish_invalid_export_names() {
    let temp = tempfile::tempdir().unwrap();
    let failed = build(
        temp.path(),
        include_str!("../examples/inventory-lookup.gilt"),
        "modules",
    );
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("generic function"));
    assert!(!temp.path().join("modules").exists());
}

#[test]
fn runtime_modules_reject_contracts_without_publication() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let failed = build(
        dir,
        "record R { n:u8 } fn wrap(n:u8) -> R ensures result.n == n; { R { n: 0 } }",
        "modules",
    );
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("contracts or recursion in `wrap`"));
    assert!(!dir.join("modules").exists());
}

#[test]
fn wasm_counts_both_parameter_slots_of_each_option() {
    let params = (0..500)
        .map(|i| format!("x{i}:Option<u8>,"))
        .collect::<String>();
    let source = format!("fn wide({params}y:bool)->bool {{y}}");
    let temp = tempfile::tempdir().unwrap();
    let failed = build(temp.path(), &source, "modules");
    assert!(!failed.status.success());
    assert!(
        String::from_utf8_lossy(&failed.stderr).contains("exceeds 1000 parameter slots"),
        "{failed:?}"
    );
    assert!(!temp.path().join("modules").exists());
}

#[test]
fn oversized_record_exports_fail_before_module_creation() {
    let mut source = String::from("record Row0 { n: u64 }\n");
    for i in 1..=10 {
        let prev = i - 1;
        source.push_str(&format!(
            "record Row{i} {{ left: Row{prev}, right: Row{prev} }}\n"
        ));
    }
    source.push_str("fn copy(row: Row10) -> Row10 { row }");
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    assert!(
        build(
            dir,
            include_str!("../examples/transfer_result.gilt"),
            "previous"
        )
        .status
        .success()
    );
    let artifacts = || {
        ["program.mjs", "program.wasm", "build.json"]
            .map(|file| fs::read(dir.join("previous").join(file)).unwrap())
    };
    let previous = artifacts();
    let failed = build(dir, &source, "next");
    assert!(!failed.status.success());
    assert!(
        String::from_utf8_lossy(&failed.stderr).contains("Wasm type `Row10` exceeds 1000 slots")
    );
    assert!(!dir.join("next").exists());
    assert!(!build(dir, &source, "previous").status.success());
    assert_eq!(artifacts(), previous);
}

fn run(source: &str, host: &str) {
    let dir = tempfile::tempdir().unwrap();
    let built = build(dir.path(), source, "modules");
    assert!(built.status.success(), "{built:?}");
    let report: serde_json::Value = serde_json::from_slice(&built.stdout).unwrap();
    assert_eq!(report["evidence_kind"], "runtime-checks-only");
    assert!(report["source_proof"].is_null());
    assert_eq!(report["artifacts"].as_array().unwrap().len(), 2);
    assert_eq!(report["artifacts"][0]["abi"], "gilt-js-v2");
    let output = Command::new("node")
        .current_dir(dir.path().join("modules"))
        .args(["--input-type=module", "-e", &format!(r#"
            import assert from 'node:assert/strict';
            import {{readFileSync}} from 'node:fs';
            import * as js from './program.mjs';
            const {{instance: {{exports: wasm}}}} = await WebAssembly.instantiate(readFileSync('program.wasm'));
            const max = 18446744073709551615n;
            {host}
        "#)])
        .output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
#[ignore = "requires Node"]
fn optional_results_contain_a_record_in_the_selected_case() {
    run(
        r#"
        record Item { count: u8 }
        enum Failure { Missing, Full(Item) }
        record Reply { outcome: Option<Result<Item, Failure>> }
        fn wrap(x: Result<Item, Failure>) -> Reply { Reply { outcome: Some(x) } }
    "#,
        r#"
        assert.deepEqual(js.wrap([1,[1,{count:4}]]), {outcome:[1,[1,[1,{count:4}]]]});
        assert.deepEqual(wasm.wrap(1,0,1,4),[1,1,0,1,4]);
    "#,
    );
}

#[test]
#[ignore = "requires Node"]
fn runtime_checks_intermediate_arithmetic_before_returning_records() {
    run(
        r#"
        record Value { n: u64 }
        fn add(x:u64) -> Value { Value { n: (x + 1) - 1 } }
        fn sub(x:u64) -> Value { Value { n: (x - 1) + 1 } }
        fn mul(x:u64,y:u64) -> Value { Value { n: x * y } }
        fn small(x:u8) -> bool { (x + 1) > x }
    "#,
        r#"
        for (const [name,args] of [['add',[max]],['sub',[0n]],['mul',[max,2n]],['small',[255]]]) {
            assert.throws(()=>js[name](...args),RangeError);
            assert.throws(()=>wasm[name](...args),WebAssembly.RuntimeError);
        }
        assert.deepEqual(js.mul(max,0n),{n:0n});
        assert.equal(wasm.mul(max,0n),0n);
        assert.equal(wasm.mul(max,1n),-1n);
    "#,
    );
}

#[test]
#[ignore = "requires Node"]
fn nested_inventory_preserves_tags_and_rejects_malformed_values() {
    run(
        r#"
        record Item { count: u8, price: u64 }
        enum Failure { Missing, Low(u8), High(u8) }
        record Reply { outcome: Result<Item, Failure> }
        fn wrap(x: Result<Item, Failure>) -> Reply { Reply { outcome: x } }
        fn same(a: Reply, b: Reply) -> bool { a == b }
        fn price(r: Reply) -> u64 {
            match r.outcome { Ok(i) => i.price, Err(e) => match e { High(n) => 3, Missing => 1, Low(n) => 2 } }
        }
        fn reject(high:bool) -> Reply { wrap(Err(if high { High(7) } else { Low(7) })) }
    "#,
        r#"
        const item = {count:7,price:max};
        const ok = js.wrap([0,item]);
        item.price = 1n;
        assert.equal(js.price(ok),max);
        assert(js.same(ok,js.wrap([0,{price:max,count:7}])));
        assert(!js.same(js.reject(false),js.reject(true)));
        assert.deepEqual(js.reject(true),{outcome:[1,[2,7]]});
        assert.equal(js.price(js.reject(false)),2n);
        assert.equal(js.price(js.reject(true)),3n);
        for (const bad of [[1,[3,7]],[1,[0,1n]],[1,[2,7,0n]],[0,{count:256,price:max}],[0,{count:1,price:max+1n}]])
            assert.throws(()=>js.wrap(bad),TypeError);
        assert.equal(js.price(ok),max);
        const good = wasm.wrap(0,7,max,0,0,0);
        assert.deepEqual(good,[0,7,-1n,0,0,0]);
        assert.equal(wasm.price(...good),-1n);
        assert.equal(wasm.same(...good,...good),1);
        assert.deepEqual(wasm.reject(1),[1,0,0n,2,0,7]);
        assert.equal(wasm.same(...wasm.reject(0),...wasm.reject(1)),0);
        assert.equal(wasm.price(...wasm.reject(0)),2n);
        assert.equal(wasm.price(...wasm.reject(1)),3n);
        for (const bad of [[2,0,0n,0,0,0],[1,0,0n,3,0,0],[1,0,0n,1,7,1],[0,256,0n,0,0,0]])
            assert.throws(()=>wasm.wrap(...bad),WebAssembly.RuntimeError);
        assert.equal(wasm.price(...good),-1n);
    "#,
    );
}

#[test]
#[ignore = "requires Node"]
fn transfer_balances_use_unsigned_64_bit_fields() {
    run(
        include_str!("../examples/transfer_result.gilt"),
        r#"
        assert.deepEqual(js.transfer(max,0n,max,true), {sender:0n,recipient:max,accepted:true});
        assert.deepEqual(js.transfer(max,max,1n,true), {sender:max,recipient:max,accepted:false});
        assert(js.preserves_original(js.transfer(100n,20n,30n,true)));
        assert.throws(()=>js.has_balances({sender:-1n,recipient:0n,accepted:true},0n,0n),TypeError);
        assert.deepEqual(wasm.transfer(max,0n,max,1), [0n,-1n,1]);
        assert.deepEqual(wasm.transfer(max,max,1n,1), [-1n,-1n,0]);
        assert.equal(wasm.preserves_original(...wasm.transfer(100n,20n,30n,1)),1);
        assert.throws(()=>wasm.has_balances(1n,0n,2,1n,0n),WebAssembly.RuntimeError);
    "#,
    );
}
