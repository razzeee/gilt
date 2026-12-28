use gilt::{syntax, web};
use std::{fs, process::Command};

#[test]
#[ignore = "requires Z3 and Node"]
fn form_views_preflight_every_field_before_writing() {
    let dir = tempfile::tempdir().unwrap();
    let bindings = dir.path().join("views.gilt");
    fs::write(
        &bindings,
        "view search = { query: value, busy: disabled, title: text, notice: status };",
    )
    .unwrap();
    let output = dir.path().join("app");
    let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .args([
            "build",
            "examples/transfer.proof",
            "--baseline",
            "examples/transfer.contracts.json",
            "--target",
            "web",
            "--view",
        ])
        .arg(bindings)
        .arg("--out")
        .arg(&output)
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    let host = Command::new("node")
        .current_dir(output)
        .args([
            "--input-type=module",
            "-e",
            r#"
import {search} from './program.mjs';
import assert from 'node:assert/strict';
const nodes = {
  query: {localName: 'input', type: 'search', value: 'old'},
  busy: {localName: 'button', disabled: false},
  title: {localName: 'span', textContent: 'Previous'},
  notice: {localName: 'p', textContent: 'Ready', setAttribute(k,v) { this[k] = v; }}
};
const before = {query: 'old', busy: false, title: 'Previous', notice: 'Ready'};
const next = {query: '東京😀', busy: true, title: '<img src=x>', notice: 'Loading'};
assert.deepEqual(search(nodes), before);
for (const notice of [null, {}, {localName:'p', textContent:''},
                      Object.freeze({...nodes.notice}), {...nodes.notice, textContent: 0},
                      {...nodes.notice, localName:'input'},
                      {...nodes.notice, localName:'script'}]) {
  assert.throws(() => search({...nodes, notice}, next), /notice/);
  assert.deepEqual(search(nodes), before);
}
assert.throws(() => search({...nodes, query: {...nodes.query, type: 'file'}}, next), /query/);
assert.throws(() => search({...nodes, query: {...nodes.query, value: '\uDFFF'}}), /query/);
assert.throws(() => search(nodes, {...next, extra: true}), TypeError);
assert.throws(() => search({...nodes, title: nodes.notice}, next), /overlap/);
const container = {...nodes.title, contains: child => child === nodes.query};
assert.throws(() => search({...nodes, title: container}, next), /overlap/);
assert.deepEqual(search(nodes), before);
for (const invalid of [{busy: 1}, {notice: '\uD800'}, {title: null}]) {
  assert.throws(() => search(nodes, {...next, ...invalid}), TypeError);
  assert.deepEqual(search(nodes), before);
}

search(nodes, next);
assert.deepEqual(search(nodes), next);
assert.equal(nodes.title.textContent, '<img src=x>');
assert.equal(nodes.notice.role, 'status');
search(nodes, before);
assert.deepEqual(search(nodes), before);
"#,
        ])
        .output()
        .unwrap();
    assert!(host.status.success(), "{host:?}");
}

#[test]
fn form_views_reject_invalid_declarations() {
    let program = syntax::parse("fn enabled(x:bool)->bool { x }").unwrap();
    for bad in [
        "view search = {};",
        "view search = {query: value, query: disabled};",
        "view search = {query: innerHTML};",
        "view search = {query: text,};",
        "view search = {query: status",
        "view search = {query: value}; view search = enabled hidden;",
    ] {
        assert!(web::views(&program, bad).is_err(), "{bad}");
    }
    assert!(web::view_module(&program, "view search = {query: value};", false).is_err());
}

#[test]
fn views_only_write_typed_dom_properties() {
    let program =
        syntax::parse("fn enabled(x:bool)->bool { x } fn choice(x:u8)->u8 { x }").unwrap();
    for bad in [
        "view x = unknown hidden;",
        "view enabled = enabled hidden;",
        "view x = choice hidden;",
        "view x = enabled innerHTML;",
        "view x = enabled text [\"yes\"];",
        "view x = choice aria_sort [\"bad\"];",
        "view x = enabled hidden; view x = enabled hidden;",
    ] {
        assert!(web::views(&program, bad).is_err(), "{bad}");
    }
    let js=web::views(&program,r#"view message = choice text ["</script>", "ok"]; view toggle = enabled hidden; view select = enabled aria_pressed;"#).unwrap();
    assert!(!js.contains("</script>"));
    let d = tempfile::tempdir().unwrap();
    fs::write(d.path().join("view.mjs"), web::emit(&program) + &js).unwrap();
    let result = Command::new("node")
        .current_dir(d.path())
        .args([
            "--input-type=module",
            "-e",
            r#"
        import {message,toggle,select} from './view.mjs';
        import assert from 'node:assert/strict';
        const node={setAttribute(k,v){this[k]=v}};
        message(node,0n);
        assert.equal(node.textContent,'</script>');
        assert.throws(()=>message(node,2n),RangeError);
        assert.throws(()=>message(node,1),TypeError);
        assert.throws(()=>message(node),TypeError);
        assert.equal(node.textContent,'</script>');
        toggle(node,false); select(node,true);
        assert.equal(node.hidden,false);
        assert.equal(node['aria-pressed'],'true');
    "#,
        ])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}
