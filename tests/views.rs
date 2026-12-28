use gilt::{syntax, web};
use std::{fs, process::Command};

#[test]
#[ignore = "requires Z3 and Node"]
fn form_views_preflight_every_field_before_writing() {
    let dir = tempfile::tempdir().unwrap();
    let bindings = dir.path().join("views.gilt");
    fs::write(
        &bindings,
        concat!(
            include_str!("form-events.gilt"),
            "view search = { query: value, busy: disabled, title: text, notice: status };
         view progress = { q: value, notice: status };
         view pair = { q: value, late: value };
         view toggle = { q: value, late: disabled };
         json page = { results: list(2, { title: string(12), id: u8 }) };
         json other = { results: list(3, { title: string }) };
         json sidebar = { links: list(2, { title: string }) };
         view lists = { results: list(page, title), links: list(sidebar, title) };
         view show = { results: list(page, title), notice: status };"
        ),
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
import {search, progress, pair, toggle, mount, page, other, show, sidebar, lists} from './program.mjs';
import assert from 'node:assert/strict';
assert.throws(() => mount({}, {}), /handler/);
globalThis.Node = class Node {
  #text = '';
  get textContent() { return this.#text; }
  set textContent(value) { this.#text = value; }
};
globalThis.Element = class Element extends Node {
  #tag;
  constructor(tag, properties) {
    super();
    this.#tag = tag;
    Object.assign(this, properties);
  }
  get localName() { return this.#tag; }
  get namespaceURI() { return 'ns' in this ? this.ns : 'http://www.w3.org/1999/xhtml'; }
  replaceChildren(fragment) { this.children = fragment.children; }
  setAttribute(k,v) {
    if (!(#tag in this)) throw new TypeError('Illegal invocation');
    this[k] = v;
  }
};
globalThis.HTMLInputElement = class extends Element {
  get type() { return this.inputType; }
  set type(value) { this.inputType = value; }
  #value = 'old';
  #disabled = false;
  get value() { return this.#value; }
  set value(value) { this.#value = value; }
  get disabled() { return this.#disabled; }
  set disabled(value) { this.#disabled = value; }
};
globalThis.HTMLButtonElement = class extends Element {
  #disabled = false;
  get disabled() { return this.#disabled; }
  set disabled(value) { this.#disabled = value; }
};
globalThis.HTMLTextAreaElement = class extends Element {
  #value;
  #disabled;
  set value(value) { this.#value = value; }
  set disabled(value) { this.#disabled = value; }
};
const q = new HTMLInputElement('input', {type:'text'});
const file = new HTMLInputElement('input', {type:'file'});
Object.defineProperty(file, 'type', {get: () => 'text'});
assert.throws(() => pair({q, late:file}, {q:'changed', late:'new'}), /late/);
assert.equal(q.value, 'old');
for (const [view, key, value] of [[pair, 'value', 'new'], [toggle, 'disabled', true]]) {
  const late = new HTMLInputElement('input', {type:'text'});
  const proto = Object.create(HTMLInputElement.prototype);
  Object.defineProperty(proto, key, {
    get: Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, key).get,
    set: Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, key).set
  });
  Object.setPrototypeOf(late, proto);
  assert.throws(() => view({q, late}, {q:'changed', late:value}), /late/);
  assert.equal(q.value, 'old');
}
for (const notice of [
  {localName: 'p', textContent: '', setAttribute: Element.prototype.setAttribute},
  new Element('p')
]) {
  if (notice instanceof Element) {
    Object.defineProperty(notice, 'textContent', {
      get() { return 'old'; },
      set: Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set
    });
  }
  assert.throws(() => progress({q, notice}, {q:'changed', notice:'Loading'}), /notice/);
  assert.equal(q.value, 'old');
  assert.equal(notice.role, undefined);
}
const nodes = {
  query: new HTMLInputElement('input', {type: 'search'}),
  busy: new HTMLButtonElement('button'),
  title: new Element('span', {textContent: 'Previous'}),
  notice: new Element('p', {textContent: 'Ready'})
};
const before = {query: 'old', busy: false, title: 'Previous', notice: 'Ready'};
const next = {query: '東京😀', busy: true, title: '<img src=x>', notice: 'Loading'};
assert.deepEqual(search(nodes), before);
for (const notice of [new Element('p', {textContent:'', setAttribute: Set.prototype.add}),
                      null, {}, {localName:'p', textContent:''},
                      Object.defineProperty(new Element('p'), 'textContent', {value:''}),
                      new Element('p', {textContent: 0}),
                      new Element('input', {textContent:''}),
                      new Element('script', {textContent:''})]) {
  assert.throws(() => search({...nodes, notice}, next), /notice/);
  assert.deepEqual(search(nodes), before);
}
const query = new HTMLInputElement('input', {type: 'file'});
assert.throws(() => search({...nodes, query}, next), /query/);
query.type = 'text';
query.value = '\uDFFF';
assert.throws(() => search({...nodes, query}), /query/);
assert.throws(() => search(nodes, {...next, extra: true}), TypeError);
assert.throws(() => search({...nodes, title: nodes.notice}, next), /overlap/);
const container = new Element('span', {textContent:'', contains: child => child === nodes.query});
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
const ownerDocument = {
  createDocumentFragment: () => ({children: [], append(item) { this.children.push(item); }}),
  createElement(tag) { return this.createElementNS('http://www.w3.org/1999/xhtml', tag); },
  createElementNS(ns, tag) {
    return new Element(tag, {ns, ownerDocument:this, append(text) {
      this.childNodes = [text];
      this.textContent = text.data;
    }});
  },
  createTextNode: data => ({nodeType: 3, data})
};
const results = new Element('ul', {ownerDocument});
const targets = {results, notice: nodes.notice};
const data = page('{"results":[{"title":"<img src=x>","id":1},{"title":"東京","id":2}]}');
show(targets, {...data, notice:'Found'});
assert.deepEqual(results.children.map(item => [item.localName, item.childNodes]), [
  ['li', [{nodeType:3, data:'<img src=x>'}]],
  ['li', [{nodeType:3, data:'東京'}]]
]);
const previous = results.children;
const snapshot = show(targets);
assert.deepEqual(snapshot, {results:['<img src=x>', '東京'], notice:'Found'});
const xml = {...ownerDocument, createElement(tag) { return this.createElementNS(null, tag); }};
const xmlTargets = {...targets, results:xml.createElementNS('http://www.w3.org/1999/xhtml', 'ol')};
show(xmlTargets, {...data, notice:'Found'});
assert.deepEqual(show(xmlTargets), snapshot);
assert.throws(() => show(targets, snapshot), /results/);
const ordered = new Element('ol', {
  ownerDocument, children:[new Element('li', {textContent:'😀'.repeat(12)})]
});
assert.deepEqual(show({...targets, results:ordered}).results, ['😀'.repeat(12)]);
ordered.children[0].textContent = '';
assert.deepEqual(show({...targets, results:ordered}).results, ['']);
for (const children of [
  [new Element('span')],
  [new Element('li', {ns:'http://www.w3.org/2000/svg'})],
  [new Element('li', {textContent:'\uD800'})],
  [new Element('li', {textContent:'x'.repeat(13)})],
  [new Element('li'), new Element('li'), new Element('li')]
]) {
  ordered.children = children;
  assert.throws(() => show({...targets, results:ordered}), /results/);
}
const empty = {...page('{"results":[]}'), notice:'Empty'};
for (const tag of ['ul', 'ol']) {
  const links = new Element(tag, {ownerDocument, ns:'http://www.w3.org/2000/svg'});
  const values = {results:empty.results, ...sidebar('{"links":[]}')};
  assert.throws(() => lists({results, links}, values), /links/);
  assert.throws(() => lists({results, links}), /links/);
  assert.equal(results.children, previous);
}
assert.throws(() => show({...targets, notice:null}, empty), /notice/);
assert.throws(() => show(targets, {...empty, notice:1}), /notice/);
assert.throws(() => show(targets, {...empty, results:[{title:'fake'}]}), /results/);
assert.throws(() => show(targets, {...empty, ...other('{"results":[]}')}), /results/);
assert.throws(() => show({...targets, results:new Element('div', {ownerDocument})}, empty), /results/);
results.contains = child => child === nodes.notice;
assert.throws(() => show(targets, empty), /overlap/);
delete results.contains;
results.replaceChildren = Set.prototype.add;
assert.throws(() => show(targets, empty), /results/);
delete results.replaceChildren;
assert.equal(results.children, previous);
assert.equal(nodes.notice.textContent, 'Found');
show(targets, empty);
assert.deepEqual(results.children, []);
assert.deepEqual(show(targets), {results:[], notice:'Empty'});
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
        "view show = {results: list(page, title)};",
        "json page = {results: u8}; view show = {results: list(page, title)};",
        "json page = {results: list(1,{id:u8})}; view show = {results: list(page, id)};",
        "json page = {r:list(1,{t:optional string})}; view show = {r:list(page,t)};",
        "json page = {r:list(1,{t:nullable string})}; view show = {r:list(page,t)};",
        "view search = {query: text,};",
        "view search = {query: status",
        "view search = {query: value}; view search = enabled hidden;",
        "view mount = {query: input};",
        "view mount = {search: submit default};",
        "view mount = {search: submit prevent, query: value};",
        "view mount = {query: value, stop: cancel allow};",
        "view mount = {retry: click allow, retry: cancel prevent};",
    ] {
        assert!(web::views(&program, bad).is_err(), "{bad}");
    }
    assert!(web::view_module(&program, "view search = {query: value};", false).is_err());
    let events = include_str!("form-events.gilt");
    assert!(web::view_module(&program, events, false).is_err());
    web::views(&program, events).unwrap();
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
    fs::write(
        d.path().join("view.mjs"),
        web::emit(&program).unwrap() + &js,
    )
    .unwrap();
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
