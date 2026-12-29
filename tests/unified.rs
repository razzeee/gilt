use gilt::{audit, check, engine, syntax, web};
use serde_json::Value;
mod browser;
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

#[test]
fn hints_distinguish_permitted_results_from_counterexamples() {
    let report = serde_json::to_value(audit::audit(
        "
        fn identity(x: u8) -> u8 ensures result >= x; { x }
        fn saturated(x: u8) -> u8 ensures result >= x; { if x == 255 { x } else { x + 1 } }
        fn exact(x: u8) -> u8 ensures result <= x; ensures result == x; { x }
        fn large(x: u64) -> u64 ensures result >= x; { x }
    ",
    ))
    .unwrap();
    assert_eq!(report["status"], "completed");
    assert_eq!(report["hints"].as_array().unwrap().len(), 1);
    assert_eq!(report["hints"][0]["function"], "identity");
    assert_eq!(report["hints"][0]["permitted_input"], 0);
    assert_eq!(report["hints"][0]["permitted_result"], 1);
    assert_eq!(report["skipped"][0], "large");
    assert_eq!(
        audit::audit("fn bad(x: u8) -> u8 ensures result >= x; { 0 }").status,
        "failed"
    );
}

#[test]
fn failure_traces_selected_arm_without_evaluating_the_other() {
    let source = "fn f(x: u8) -> u8 ensures result == x; { if x == 0 { 1 } else { x - 1 } }";
    let report = check(source, false);
    let d = &report.diagnostics[0];
    assert_eq!(&source[d.start..d.end], "result == x");
    let b = d.branch.as_ref().unwrap();
    assert_eq!(&source[b.guard.clone()], "x == 0");
    assert!(b.condition);
    assert_eq!(&source[b.selected.clone()], "1");
    assert_eq!(serde_json::to_value(&b.result).unwrap(), 1);
}

#[test]
#[ignore = "requires Z3 and GCC"]
fn host_executable_is_the_default() {
    for options in [&[][..], &["--target", "native", "--emit", "exe"]] {
        let temp = tempfile::tempdir().unwrap();
        let out = temp.path().join("app");
        let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .args([
                "build",
                "examples/transfer.proof",
                "--baseline",
                "examples/transfer.contracts.json",
            ])
            .args(options)
            .arg("--out")
            .arg(&out)
            .output()
            .unwrap();
        assert!(build.status.success(), "{build:?}");
        let report: Value = serde_json::from_slice(&build.stdout).unwrap();
        assert_eq!(report["target"], "native");
        fs::write(out.join("input"), "1 42 0 7 1\n").unwrap();
        let result = Command::new(out.join("program"))
            .stdin(fs::File::open(out.join("input")).unwrap())
            .output()
            .unwrap();
        assert!(result.status.success());
        assert_eq!(result.stdout, b"35\n");
    }
}

#[test]
fn browser_json_rejects_malformed_declarations_before_emission() {
    let program = syntax::parse("fn keep(x: u8) -> u8 { x }").unwrap();
    assert!(
        web::views(
            &program,
            "json decode = { a:list(1,{b:list(1,{c:list(1,{d:list(1,{id:u8})})})}) };"
        )
        .is_ok()
    );
    for bad in [
        "json keep = { id: u64 };",
        "json decode = { id: u64, id: string };",
        "json decode = { id: number };",
        "json decode = { };",
        "json decode = { id: u64,",
        "json decode = { hits: list(0, { id: u64 }) };",
        "json decode = { hits: list(2, string) };",
        "json decode = { hits: list(2, { id: optional optional u8 }) };",
        "json decode = { hits: list(2, { id: string(1048577) }) };",
        "json decode = { a:list(1,{b:list(1,{c:list(1,{d:list(1,{e:list(1,{id:u8})})})})}) };",
    ] {
        let error = web::views(&program, bad).unwrap_err();
        assert!(error.contains("at byte"), "{bad}: {error}");
    }
    assert!(web::view_module(&program, "json decode = { id: u64 };", false).is_err());
    let field = "a".repeat(254);
    let schema = format!("json page = {{ rows: list(1, {{ {field}: bool }}) }};");
    let error = web::native_json_module(&program, &schema).err().unwrap();
    assert_eq!(&schema[error.start..error.end], field);
    assert!(error.message.contains("page.rows.") && error.message.contains("253"));
    for unsupported in [
        "json page = { a:list(1,{b:list(1,{c:list(1,{d:list(1,{e:list(1,{id:u8})})})})}) };",
        "json hit = { id: u64 }; string join = concat;",
        "view show = { title: text };",
    ] {
        assert!(web::native_json_module(&program, unsupported).is_err());
    }
}

fn gilt_in(dir: &Path) -> impl Fn(&[&str]) -> std::process::Output + '_ {
    move |args| {
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap()
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
#[ignore = "requires GCC, Z3 and Node"]
fn shared_json_uses_one_review_on_native_and_web() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let run = gilt_in(dir);
    let schema =
        "json hit = { title: nullable string(4), rank: optional u8, active: bool, id: u64 };
        json page = { rows: optional nullable list(3, {
            id: optional u64, title: optional nullable string(2), rank: optional u8, note: optional string,
            a: optional list(1, { b: list(1, { c: list(1, { n: u8 }) }) })
        }) };
        json wide = { rows: list(100000, {
            a:optional bool,b:optional bool,c:optional bool,d:optional bool,
            e:optional bool,f:optional bool,g:optional bool,h:optional bool,
            i:optional bool,j:optional bool,k:optional bool,l:optional bool,
            m:optional bool,n:optional bool,o:optional bool,p:optional bool
        }) };";
    fs::write(dir.join("record.gilt"), schema).unwrap();
    fs::write(
        dir.join("policy.gilt"),
        "fn keep(n: u8) -> u8 ensures result == n; { n }",
    )
    .unwrap();
    let review = run(&[
        "baseline",
        "policy.gilt",
        "--view",
        "record.gilt",
        "--out",
        "base",
    ]);
    assert!(review.status.success(), "{review:?}");
    let trusted = fs::read(dir.join("base")).unwrap();
    for (target, options) in [
        ("native", &["--backend", "c", "--emit", "sharedlib"][..]),
        ("web", &[][..]),
    ] {
        let mut args = vec![
            "build",
            "policy.gilt",
            "--baseline",
            "base",
            "--target",
            target,
            "--view",
            "record.gilt",
            "--out",
            target,
        ];
        args.extend_from_slice(options);
        fs::write(dir.join("record.gilt"), schema.replace("u64", "u8")).unwrap();
        let rejected = run(&args);
        assert!(!rejected.status.success());
        assert!(
            String::from_utf8_lossy(&rejected.stderr).contains("contract-changed: hit.id.type")
        );
        assert!(!dir.join(target).exists());
        fs::write(dir.join("record.gilt"), schema.replace("list(3", "list(4")).unwrap();
        let changed = run(&args);
        assert!(!changed.status.success());
        assert!(
            String::from_utf8_lossy(&changed.stderr).contains("contract-changed: page.rows.limit")
        );
        assert!(!dir.join(target).exists());
        fs::write(dir.join("record.gilt"), schema).unwrap();
        let built = run(&args);
        assert!(built.status.success(), "{built:?}");
        let manifest: Value =
            serde_json::from_slice(&fs::read(dir.join(target).join("build.json")).unwrap())
                .unwrap();
        assert_eq!(
            manifest["runtime_only_json"],
            serde_json::json!(["hit", "page", "wide"])
        );
        assert_eq!(fs::read(dir.join("base")).unwrap(), trusted);
    }
    fs::write(dir.join("caller.c"), include_str!("shared_record.c")).unwrap();
    let compiled = Command::new("gcc")
        .current_dir(dir)
        .args([
            "-std=c11",
            "-Inative",
            "caller.c",
            "-Lnative",
            "-lprogram",
            "-Wl,-rpath,$ORIGIN/native",
            "-o",
            "caller",
        ])
        .output()
        .unwrap();
    assert!(compiled.status.success(), "{compiled:?}");
    let native = Command::new(dir.join("caller")).output().unwrap();
    assert!(native.status.success(), "{native:?}");
    let web = browser::node(&dir.join("web")).arg(r#"
        import {hit,wide} from './program.mjs';
        import assert from 'node:assert/strict';
        const rows = n => '{"rows":[' + '{},'.repeat(n-1) + '{}]}';
        assert.equal(wide(rows(65536)).rows.length,65536);
        assert.throws(() => wide(rows(100000)), e =>
          e.path === '$.rows[65536]' && e.reason === 'allocation limit');
        const record = hit(String.raw`{"title":"東🦊\u0000\n","active":true,"rank":255,"id":"18446744073709551615"}`);
        assert.equal(record.id, 18446744073709551615n);
        assert.equal(hit.encode(record), String.raw`{"active":true,"id":"18446744073709551615","rank":255,"title":"東🦊\u0000\n"}`);
        const prefix = 'private'.repeat(100);
        const paths = new Set();
        for (const key of [prefix + 'A', prefix + 'B', 'private']) {
          assert.throws(() => hit.encode({...record, [key]: 'secret'}), e => {
            assert.equal(e.reason, 'unknown field');
            assert.equal(e.expected, 'declared field');
            assert.match(e.path, /^\$\[@4#[0-9a-f]{8}\]$/);
            assert.ok(String(e).length < 100 && !/private|secret/.test(String(e)));
            paths.add(e.path);
            return true;
          });
        }
        assert.equal(paths.size, 3);
        const sparse = '{"active":false,"id":"0","title":null}';
        assert.equal(hit.encode(hit(sparse)), sparse);
        for (const [text, path] of [
          [String.raw`{"id":"1","\u0069d":"secret"}`, '$.id'],
          [String.raw`{"title":"\ud800"}`, '$.title'],
          ['{"title":"\ud83e\\udd8a"}', '$.title'],
          ['{"title":"secret"}', '$.title'],
          ['{"rank":256}', '$.rank'],
          ['{"rank":null}', '$.rank'],
          ['{"active":false,"id":"0"}', '$.title'],
          ['{"other":"secret"}', '$[@1:8]'],
          ['{"active":false}', '$.id']
        ]) assert.throws(() => hit(text), e => e.path === path && !String(e).includes('secret'));
    "#).output().unwrap();
    assert!(web.status.success(), "{web:?}");
    let lists = browser::node(&dir.join("web"))
        .arg(include_str!("shared_lists.mjs"))
        .output()
        .unwrap();
    assert!(lists.status.success(), "{lists:?}");
}

#[test]
#[ignore = "requires Z3"]
fn browser_review_preserves_response_shapes_and_transition_contracts() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let run = gilt_in(dir);
    let policy = "fn accept(ticket:u8, current:u8)->bool ensures result == (ticket == current); { ticket == current }";
    let view = "json page = { hits: list(3, { id: u64, title: optional nullable string(8) }) };";
    fs::write(dir.join("policy.gilt"), policy).unwrap();
    fs::write(dir.join("view.gilt"), view).unwrap();
    let review = run(&[
        "baseline",
        "policy.gilt",
        "--view",
        "view.gilt",
        "--out",
        "base",
    ]);
    assert!(review.status.success(), "{review:?}");
    let trusted = fs::read(dir.join("base")).unwrap();
    let build = |view_args: &[&str]| {
        let mut args = vec![
            "build",
            "policy.gilt",
            "--baseline",
            "base",
            "--target",
            "web",
            "--out",
            "app",
        ];
        args.extend_from_slice(view_args);
        run(&args)
    };
    let bindings = ["--view", "view.gilt"];
    for (invalid, token) in [
        ("json page = { id: number };", "number"),
        ("json first = { ok: bool };\njson page = { id: @ };", "@"),
        ("json page = { id: u64, id: string(8) };", "id"),
        ("view show = { title: text, title: status };", "title"),
    ] {
        fs::write(dir.join("view.gilt"), invalid).unwrap();
        let start = invalid.rfind(token).unwrap();
        let end = start + token.len();
        let mut args = vec![
            "baseline",
            "policy.gilt",
            "--view",
            "view.gilt",
            "--out",
            "bad",
        ];
        let human = run(&args);
        assert_eq!(human.status.code(), Some(1), "{human:?}");
        let text = String::from_utf8_lossy(&human.stdout);
        assert!(
            text.contains("view.gilt:") && text.contains(token),
            "{text}"
        );
        assert!(!dir.join("bad").exists());
        args.push("--json");
        let json = run(&args);
        assert_eq!(json.status.code(), Some(1), "{json:?}");
        let report: Value = serde_json::from_slice(&json.stdout).unwrap();
        assert_eq!(report["status"], "failed");
        let diagnostic = &report["diagnostics"][0];
        assert!(
            diagnostic["message"]
                .as_str()
                .unwrap()
                .contains("view.gilt")
        );
        assert_eq!(diagnostic["start"], start);
        assert_eq!(diagnostic["end"], end);
        assert!(!dir.join("bad").exists());
        let failed = build(&bindings);
        assert!(!failed.status.success());
        let error = String::from_utf8_lossy(&failed.stderr);
        assert!(
            error.contains("view.gilt") && error.contains(&format!("byte {start}..{end}")),
            "{error}"
        );
        assert!(!dir.join("app").exists());
    }
    for (before, after, detail) in [
        ("u64", "u8", "page.hits[].id.type: expected u64, found u8"),
        ("id:", "key:", "page.hits[].id: missing field"),
        ("list(3", "list(4", "page.hits.limit: expected 3, found 4"),
        (
            "string(8)",
            "string(9)",
            "page.hits[].title.limit: expected 8, found 9",
        ),
        (
            "optional ",
            "",
            "page.hits[].title.optional: expected true, found false",
        ),
        (
            "nullable ",
            "",
            "page.hits[].title.nullable: expected true, found false",
        ),
        ("page", "other", "missing JSON decoder `page`"),
    ] {
        fs::write(dir.join("view.gilt"), view.replace(before, after)).unwrap();
        let rejected = build(&bindings);
        assert!(!rejected.status.success(), "{before}");
        let error = String::from_utf8_lossy(&rejected.stderr);
        assert!(
            error.contains("contract-changed") && error.contains("view.gilt"),
            "{error}"
        );
        assert!(error.contains(detail), "{error}");
        assert_eq!(fs::read(dir.join("base")).unwrap(), trusted);
        assert!(!dir.join("app").exists());
    }
    assert!(!build(&[]).status.success());
    fs::write(dir.join("view.gilt"), view).unwrap();
    fs::write(
        dir.join("policy.gilt"),
        policy.replace("result == (ticket == current)", "true"),
    )
    .unwrap();
    let weakened = build(&bindings);
    assert!(!weakened.status.success());
    let report: Value = serde_json::from_slice(&weakened.stdout).unwrap();
    assert_eq!(report["diagnostics"][0]["code"], "contract-changed");
    assert_eq!(fs::read(dir.join("base")).unwrap(), trusted);
    assert!(!dir.join("app").exists());
    fs::write(dir.join("policy.gilt"), policy).unwrap();
    let accepted = build(&bindings);
    assert!(accepted.status.success(), "{accepted:?}");
    assert_eq!(fs::read(dir.join("base")).unwrap(), trusted);
}

#[test]
#[ignore = "requires Z3 and Node"]
fn browser_json_decodes_exact_immutable_records() {
    let temp = tempfile::tempdir().unwrap();
    let view = temp.path().join("bindings.gilt");
    fs::write(
        &view,
        "json decodeHit = { title: string, active: bool, rank: u8, id: u64 };
         json decodePage = { results: list(3, { title: optional nullable string(2), rank: optional u8 }), next: optional list(1, { id: nullable u64 }) };",
    )
    .unwrap();
    let out = temp.path().join("app");
    let build = browser::build(&view, &out).output().unwrap();
    assert!(build.status.success(), "{build:?}");
    let manifest: Value =
        serde_json::from_slice(&fs::read(out.join("build.json")).unwrap()).unwrap();
    assert_eq!(
        manifest["runtime_only_json"],
        serde_json::json!(["decodeHit", "decodePage"])
    );
    let result = browser::node(&out)
        .arg(
            r#"
            import assert from 'node:assert/strict';
            import {decodeHit, decodePage} from './program.mjs';
            const page = decodePage('{"results":[{},{"title":null},{"title":""}]}');
            assert.deepEqual(page.results, [{}, {title:null}, {title:''}]);
            assert(Object.isFrozen(page.results) && page.results.every(Object.isFrozen));
            assert.deepEqual(decodePage('{"results":[]}'), {results:[]});
            assert.deepEqual(decodePage('{"results":[{"rank":7}]}').results, [{rank:7}]);
            assert.deepEqual(decodePage('{"results":[],"next":[{"id":null}]}').next, [{id:null}]);
            assert.equal(decodePage('{"results":[{"title":"🦊東"}]}').results[0].title, '🦊東');
            let current = page;
            function invalid(input, path, expected, reason) {
              assert.throws(() => { current = decodePage(input); }, error => {
                assert(error instanceof TypeError);
                assert.deepEqual([error.path, error.expected, error.reason], [path, expected, reason]);
                assert(!String(error).includes('secret') && !JSON.stringify(error).includes('secret'));
                return true;
              });
              assert.equal(current, page);
            }
            invalid('{"results":[{},{"title":"secret"}]}', '$.results[1].title', 'string', 'scalar limit exceeded');
            const escaped = String.raw`\ud83e\udd8a\"`;
            assert.equal(decodePage(`{"results":[{"title":"${escaped}"}]}`).results[0].title, '🦊"');
            invalid(`{"results":[{},{"title":"${escaped}\\u0041${'x'.repeat(1000000)}\\q"}]}`,
              '$.results[1].title', 'string', 'scalar limit exceeded');
            invalid('{"results":[{},{},{},{}]}', '$.results[3]', 'record', 'item limit exceeded');
            invalid('{"results":[{"title":{}}]}', '$.results[0].title', 'string', 'expected JSON string');
            invalid('{"results":[{"title":null,"title":""}]}', '$.results[0].title', 'string', 'duplicate field');
            const prefix64 = 'a'.repeat(64);
            invalid(`{"results":[{"title":"🦊", "${prefix64}x":"secret"}]}`,
              '$.results[0][@27:94]', 'declared field', 'unknown field');
            invalid(`{"results":[{"title":"🦊",  "${prefix64}y":"secret"}]}`,
              '$.results[0][@28:95]', 'declared field', 'unknown field');
            invalid('{"results":null}', '$.results', 'list', 'expected list');
            invalid('{"results":[{"rank":null}]}', '$.results[0].rank', 'u8', 'invalid value');
            invalid('{"results":[],"next":[{}]}', '$.next[0].id', 'u64', 'missing field');
            invalid('{}', '$.results', 'list', 'missing field');
            const full = '{"results":[{"title":"🦊"}]}'.padEnd(1048574);
            assert.equal(decodePage(full).results.length, 1);
            invalid(full + ' ', '$', 'record', 'input byte limit exceeded');
            const text = String.raw` { "id":"18446744073709551615","rank":255,
              "active":true,"title":"東京\ud83e\udd8a\u0000\""} `;
            const hit = decodeHit(text);
            assert.deepEqual(hit, {title:'東京🦊\0"', active:true, rank:255, id:18446744073709551615n});
            assert.equal(decodeHit.encode(hit),
              String.raw`{"active":true,"id":"18446744073709551615","rank":255,"title":"東京🦊\u0000\""}`);
            assert.equal(decodeHit.encode({rank:0, title:'', id:9007199254740993n, active:false}),
              '{"active":false,"id":"9007199254740993","rank":0,"title":""}');
            for (const [field, value] of [['id', 42], ['id', 1n << 64n], ['rank', 1n],
                                          ['rank', NaN], ['title', 'secret\ud800'], ['active', 1]])
              assert.throws(() => decodeHit.encode({...hit, [field]:value}),
                e => e.path === `$.${field}` && !String(e).includes('secret'));
            assert(Object.isFrozen(hit));
            assert.deepEqual(decodeHit('{"title":"","active":false,"id":"0","rank":0}'),
              {title:'', active:false, rank:0, id:0n});
            let state = hit;
            const reject = input => {
              assert.throws(() => { state = decodeHit(input); }, TypeError);
              assert.equal(state, hit);
            };
            const prefix = '{"title":"new","rank":1,"active":false,';
            for (const id of ['"18446744073709551616"', '"01"', '"-1"', '"+1"', '"1.0"',
                              '"1e2"', '" 1"', '1', '9007199254740993', 'null'])
              reject(prefix + '"id":' + id + '}');
            for (const extra of ['"id":"3",', '"\\u0069d":"3",', '"unknown":1,',
                                 '"__proto__":{},', '"constructor":true,'])
              reject(prefix + extra + '"id":"2"}');
            for (const rank of ['256', '-1', '01', '"1"', '1e0', '1.00000000000000001'])
              reject(text.replace('255', rank));
            for (const bad of [null, {}, '[]', '{}', text + 'null', text.trim() + '\u00a0',
                               text.replace('"active":true,', ''), text.replace('true', '"true"'),
                               text.replace('東京', '\\ud800'), text.replace('東京', '\udfff'),
                               text.replace('東京', '\\x41'), text.replace('}', ',}')])
              reject(bad);
        "#,
        )
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
}

#[test]
#[ignore = "requires Z3 and Node"]
fn browser_strings_preserve_scalar_sequences() {
    let temp = tempfile::tempdir().unwrap();
    let view = temp.path().join("bindings.gilt");
    fs::write(&view, "string join = concat;\nstring same = equal;").unwrap();
    let out = temp.path().join("app");
    let build = |targets: &[&str], output: &Path| {
        browser::build(&view, output)
            .args(targets)
            .output()
            .unwrap()
    };
    let mixed = temp.path().join("mixed");
    let rejected = build(&["--target", "wasm"], &mixed);
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("string bindings require web only"));
    assert!(!mixed.exists());
    let build = build(&[], &out);
    assert!(build.status.success(), "{build:?}");
    let manifest: Value =
        serde_json::from_slice(&fs::read(out.join("build.json")).unwrap()).unwrap();
    assert_eq!(
        manifest["runtime_only_strings"],
        serde_json::json!(["join", "same"])
    );
    let result = browser::node(&out)
        .arg(
            r#"
            import assert from 'node:assert/strict';
            import {join, same} from './program.mjs';
            const text = 'e\u0301\0🦊東京<b>';
            assert.equal(join('e', '\u0301\0🦊東京<b>'), text);
            assert.equal(join('', text), text);
            assert.equal(same(text, 'e\u0301\0\ud83e\udd8a東京<b>'), true);
            assert.equal(same('é', 'e\u0301'), false);
            assert.equal(same('a\0b', 'a\0c'), false);
            assert.equal(same('', ''), true);
            for (const op of [join, same]) {
                for (const bad of ['\ud800', 'a\udfff', '\ud800b', null, 1, new String('x')]) {
                    assert.throws(() => op(bad, ''), TypeError);
                    assert.throws(() => op('x', bad), TypeError);
                }
                assert.throws(() => op('\ud800', '\udc00'), TypeError);
                assert.throws(() => op('x', 'y', 'z'), TypeError);
            }
        "#,
        )
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
}

#[test]
#[ignore = "requires Z3 and Node"]
fn browser_string_length_drives_a_proved_policy() {
    let temp = tempfile::tempdir().unwrap();
    let run = gilt_in(temp.path());
    let policy = "fn fits(n:u64)->bool ensures result == (n <= 2); { n < 3 }";
    let file = temp.path().join("policy.gilt");
    fs::write(&file, policy).unwrap();
    assert!(
        run(&["baseline", "policy.gilt", "--out", "base"])
            .status
            .success()
    );
    fs::write(
        temp.path().join("bindings.gilt"),
        "string count = length;\nstring part = slice;",
    )
    .unwrap();
    let build = || {
        run(&[
            "build",
            "policy.gilt",
            "--baseline",
            "base",
            "--target",
            "web",
            "--view",
            "bindings.gilt",
            "--out",
            "app",
        ])
    };
    let unsupported = policy.replace("(n <= 2)", "part(n, 0, 1)");
    fs::write(&file, &unsupported).unwrap();
    let invalid = build();
    assert!(!invalid.status.success());
    let report: Value = serde_json::from_slice(&invalid.stdout).unwrap();
    let diagnostic = &report["diagnostics"][0];
    let start = diagnostic["start"].as_u64().unwrap() as usize;
    let end = diagnostic["end"].as_u64().unwrap() as usize;
    assert_eq!(&unsupported[start..end], "part(n, 0, 1)");
    fs::write(&file, policy.replace("n < 3", "n < 4")).unwrap();
    let rejected = build();
    assert!(!rejected.status.success());
    let report: Value = serde_json::from_slice(&rejected.stdout).unwrap();
    assert_eq!(report["diagnostics"][0]["counterexample"]["n"], 3);
    assert!(!temp.path().join("app").exists());
    fs::write(&file, policy).unwrap();
    let built = build();
    assert!(built.status.success(), "{built:?}");
    let result = browser::node(temp.path())
        .arg(
            r#"
            import assert from 'node:assert/strict';
            import {count, fits, part} from './app/program.mjs';
            assert.equal(count(''), 0n);
            assert.equal(count('🦊'), 1n);
            assert.equal(count('e\u0301\0🦊'), 4n);
            assert.equal(fits(count('🦊東')), true);
            assert.equal(fits(count('🦊e\u0301')), false);
            assert.throws(() => count('\ud800'), TypeError);
            assert.throws(() => count('a', 'b'), TypeError);
            const text = 'e\u0301\0🦊東京';
            assert.equal(part(text, 1n, 4n), '\u0301\0🦊');
            assert.equal(part(text, 4n, 6n), '東京');
            assert.equal(part(text, 6n, 6n), '');
            assert.equal(part('', 0n, 0n), '');
            for (const [start, end] of [[-1n, 1n], [2n, 1n], [3n, 7n], [7n, 7n], [0n, 2n**64n]]) {
                assert.throws(() => part(text, start, end), RangeError);
            }
            assert.throws(() => part('a\ud800', 0n, 1n), TypeError);
            assert.throws(() => part(text, 0, 1), TypeError);
            assert.throws(() => part(text, 0n), TypeError);
        "#,
        )
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
}

#[test]
#[ignore = "requires Z3, GCC and Node"]
fn repeated_targets_publish_one_artifact_each_with_web_views() {
    let temp = tempfile::tempdir().unwrap();
    let view = temp.path().join("bindings");
    fs::write(&view, "view toggle = can_transfer hidden;").unwrap();
    for (name, flags, expected) in [
        (
            "release",
            &[
                "--target", "web", "--target", "wasm", "--target", "native", "--target", "web",
            ][..],
            vec!["native", "web", "wasm"],
        ),
        (
            "dual",
            &["--target", "native", "--target", "web"],
            vec!["native", "web"],
        ),
        (
            "modules",
            &["--target", "all", "--emit", "module"],
            vec!["web", "wasm"],
        ),
    ] {
        let out = temp.path().join(name);
        let build = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .args([
                "build",
                "examples/transfer.proof",
                "--baseline",
                "examples/transfer.contracts.json",
            ])
            .args(flags)
            .arg("--view")
            .arg(&view)
            .arg("--out")
            .arg(&out)
            .output()
            .unwrap();
        assert!(build.status.success(), "{build:?}");
        let report: Value = serde_json::from_slice(&build.stdout).unwrap();
        assert_eq!(report["targets"], serde_json::json!(expected));
        assert_eq!(report["target"], expected.join(","));
        assert_eq!(out.join("program").exists(), expected.contains(&"native"));
        assert_eq!(
            out.join("program.wasm").exists(),
            expected.contains(&"wasm")
        );
        let artifacts = report["artifacts"].as_array().unwrap();
        assert_eq!(artifacts.len(), expected.len());
        for target in expected {
            assert!(artifacts.iter().any(|a| a["target"] == target));
        }
        let result = Command::new("node").current_dir(out).args(["--input-type=module", "-e", "
            import {toggle} from './program.mjs';
            import {existsSync, readFileSync} from 'node:fs';
            const node = {};
            toggle(node,42n,0n,7n,true);
            if (node.hidden !== true) process.exit(1);
            if (existsSync('program.wasm') && !WebAssembly.validate(readFileSync('program.wasm'))) process.exit(1);
        "]).output().unwrap();
        assert!(result.status.success(), "{result:?}");
    }
}

#[test]
#[cfg(unix)]
#[ignore = "requires Z3 and GCC"]
fn all_preserves_existing_outputs_and_discards_staged_files_on_wasm_failure() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap()
    };
    fs::write(
        dir.join("app.gilt"),
        "fn small(x:u8)->u8 requires x < 10; ensures result == x; { x }",
    )
    .unwrap();
    assert!(
        run(&["baseline", "app.gilt", "--out", "base"])
            .status
            .success()
    );
    let flags = [
        "build",
        "app.gilt",
        "--baseline",
        "base",
        "--target",
        "all",
        "--out",
        "app",
    ];
    let out = dir.join("app");
    std::os::unix::fs::symlink("missing", &out).unwrap();
    let conflict = run(&flags);
    assert!(!conflict.status.success());
    assert!(
        String::from_utf8_lossy(&conflict.stderr).contains("new directory"),
        "{conflict:?}"
    );
    assert_eq!(fs::read_link(&out).unwrap(), Path::new("missing"));
    fs::remove_file(&out).unwrap();
    let failed = run(&flags);
    assert!(!failed.status.success());
    let error = String::from_utf8_lossy(&failed.stderr);
    assert!(
        error.contains("targets: native,web,wasm")
            && error.contains("wasm requires total functions"),
        "{error}"
    );
    assert!(!out.exists());
    assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
}

#[test]
fn target_listing_and_build_distinguish_missing_tools_from_unsupported_outputs() {
    let temp = tempfile::tempdir().unwrap();
    let build = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(temp.path())
            .env("PATH", temp.path())
            .env("GILT_Z3", "missing-z3")
            .arg("build")
            .args(args)
            .output()
            .unwrap()
    };
    let list = build(&["--list-targets"]);
    assert!(list.status.success(), "{list:?}");
    let rows = String::from_utf8(list.stdout).unwrap();
    assert!(rows.contains("native exe c missing gcc"));
    assert!(rows.contains("web exe unsupported"));
    assert!(rows.contains("wasm module"));
    assert!(rows.contains("missing-z3"));
    let obsolete = build(&["absent.gilt", "--target", "both"]);
    assert_eq!(obsolete.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&obsolete.stderr).contains("--target native --target web"));
    for (target, diagnostic) in [
        ("native", "missing gcc"),
        ("web", "unsupported"),
        ("both", "--target native --target web"),
    ] {
        let run = build(&[
            "absent.gilt",
            "--baseline",
            "trusted.json",
            "--target",
            target,
            "--emit",
            "exe",
            "--out",
            "app",
        ]);
        assert_eq!(run.status.code(), Some(2));
        let error = String::from_utf8(run.stderr).unwrap();
        assert!(
            error.contains(target) && error.contains(diagnostic),
            "{error}"
        );
        assert!(!temp.path().join("app").exists());
    }
}

fn build(file: &str, baseline: &str, out: &Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_gilt"))
        .args([
            "build",
            file,
            "--baseline",
            baseline,
            "--target",
            "native",
            "--target",
            "web",
            "--out",
        ])
        .arg(out)
        .output()
        .unwrap()
}

fn compare_targets(
    out: &Path,
    p: &syntax::Program,
    cases: &[(usize, Vec<u64>)],
) -> (String, String) {
    let mut inputs = String::new();
    let mut expected = String::new();
    let mut js = "import * as p from './program.mjs'; function check(call) { try { console.log(String(BigInt(call()))) } catch(e) { if(!e.message.startsWith('postcondition:')) throw e; console.log('rejected') } }\n".to_owned();
    for (index, values) in cases {
        let f = &p.functions[*index];
        let mut env = engine::Env::new();
        let mut args = Vec::new();
        inputs.push_str(&index.to_string());
        for ((name, ty), &v) in f.params.iter().zip(values) {
            inputs.push_str(&format!(" {v}"));
            let value = if *ty == syntax::Type::Bool {
                args.push((v != 0).to_string());
                engine::Value::Bool(v != 0)
            } else {
                args.push(format!("{v}n"));
                engine::Value::Number(v.into())
            };
            env.insert(name.clone(), value);
        }
        inputs.push('\n');
        js.push_str(&format!("check(() => p.{}({}));\n", f.name, args.join(",")));
        assert!(engine::admitted(f, &env, p).unwrap());
        let result = match engine::execute(f, &mut env, p).unwrap() {
            engine::Value::Bool(v) => u8::from(v).to_string(),
            engine::Value::Number(n) => n.to_string(),
            _ => panic!("expected scalar result"),
        };
        expected.push_str(&format!("{result}\n"));
    }
    fs::write(out.join("cases.txt"), inputs).unwrap();
    let native = Command::new(out.join("program"))
        .stdin(fs::File::open(out.join("cases.txt")).unwrap())
        .output()
        .unwrap();
    assert!(native.status.success());
    assert_eq!(native.stdout, expected.as_bytes());
    fs::write(out.join("check.mjs"), &js).unwrap();
    assert_eq!(node_results(out), expected);
    (
        expected,
        fs::read_to_string(out.join("program.mjs")).unwrap(),
    )
}

fn node_results(out: &Path) -> String {
    let result = Command::new("node")
        .current_dir(out)
        .arg("check.mjs")
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    String::from_utf8(result.stdout).unwrap()
}

#[test]
#[ignore = "requires Z3, GCC and Node"]
fn generated_guards_detect_shared_truncation_in_web_output() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("guards.gilt");
    let trusted = temp.path().join("trusted.json");
    let out = temp.path().join("out");
    let mut text = String::new();
    let mut cases = Vec::new();
    let mut oracle = String::new();
    let mut truncated = String::new();
    let limits = [
        1u64,
        255,
        256,
        1 << 32,
        1 << 53,
        1 << 63,
        u64::MAX - 1,
        u64::MAX,
    ];
    for (index, limit) in limits.into_iter().enumerate() {
        text.push_str(&format!(
            "fn guard_{index}(x:u64) -> u64
                ensures if x == 0 {{ result == 0 }} else {{
                    if x < {limit} {{ result == {limit} / x }} else {{ result + {limit} == x }}
                }};
                {{ if x >= {limit} {{ x - {limit} }} else {{ if x == 0 {{ 0 }} else {{ {limit} / x }} }} }}\n"
        ));
        let expected = |x: u64| match x.checked_sub(limit) {
            Some(delta) => delta,
            None => limit.checked_div(x).unwrap_or_default(),
        };
        for x in limits
            .into_iter()
            .flat_map(|v| [v - 1, v, v.saturating_add(1)])
        {
            cases.push((index, vec![x]));
            oracle.push_str(&format!("{}\n", expected(x)));
            truncated.push_str(&format!("{}\n", expected(x & 0xffff_ffff)));
        }
    }
    let mut p = syntax::parse(&text).unwrap();
    engine::validate(&mut p).unwrap();
    fs::write(&source, &text).unwrap();
    fs::write(
        &trusted,
        serde_json::to_vec(&gilt::baseline::snapshot(&p)).unwrap(),
    )
    .unwrap();
    let result = build(source.to_str().unwrap(), trusted.to_str().unwrap(), &out);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stdout)
    );
    let (actual, js) = compare_targets(&out, &p, &cases);
    assert_eq!(actual, oracle);
    let mutant = js.replace("(v_x) {\n", "(v_x) {\n  v_x = BigInt.asUintN(32, v_x);\n");
    fs::write(out.join("program.mjs"), mutant).unwrap();
    let broken = node_results(&out);
    assert_eq!(broken, truncated);
    for (i, chunk) in broken.lines().collect::<Vec<_>>().chunks(24).enumerate() {
        assert!(
            chunk
                .iter()
                .copied()
                .ne(oracle.lines().skip(i * 24).take(24))
        );
    }
}

#[test]
#[ignore = "requires Z3, GCC and Node"]
fn equivalent_edits_and_shared_emitter_errors() {
    let temp = tempfile::tempdir().unwrap();
    let values = [0, 1 << 63, u64::MAX];
    let mut search = Vec::new();
    let mut transfers = Vec::new();
    for a in values {
        for b in values {
            for flag in [0, 1] {
                search.push((1, vec![a, b, flag]));
                for amount in [0, 1, 1 << 63, u64::MAX] {
                    for index in 0..4 {
                        transfers.push((index, vec![a, b, amount, flag]));
                    }
                }
            }
        }
    }
    let text = include_str!("../examples/browser-search/policy.vts");
    let policy = web::parse(text).unwrap();
    for reverse in [false, true] {
        let file = temp.path().join("policy.vts");
        let source = if reverse {
            text.replace(
                "return active && current === ticket;",
                "return current === ticket && active;",
            )
        } else {
            text.into()
        };
        fs::write(&file, source).unwrap();
        let out = temp.path().join(format!("policy-{reverse}"));
        let run = build(
            file.to_str().unwrap(),
            "examples/browser-search/policy.contracts.json",
            &out,
        );
        assert!(run.status.success(), "{run:?}");
        let (expected, js) = compare_targets(&out, &policy, &search);
        let broken = js
            .replace(
                "(v_active && (v_current === v_ticket))",
                "(v_current === v_ticket)",
            )
            .replace("((v_current === v_ticket) && v_active)", "v_active");
        fs::write(out.join("program.mjs"), broken).unwrap();
        let output = node_results(&out);
        assert_eq!(output.lines().count(), 18);
        assert_eq!(
            output.lines().filter(|s| *s == "rejected").count(),
            if reverse { 9 } else { 0 }
        );
        assert_eq!(
            output
                .lines()
                .zip(expected.lines())
                .filter(|(a, b)| *a != "rejected" && a != b)
                .count(),
            if reverse { 0 } else { 3 }
        );
    }
    let out = temp.path().join("transfer");
    let run = build(
        "examples/transfer.proof",
        "examples/transfer.contracts.json",
        &out,
    );
    assert!(run.status.success(), "{run:?}");
    let mut p = syntax::parse(include_str!("../examples/transfer.proof")).unwrap();
    engine::validate(&mut p).unwrap();
    compare_targets(&out, &p, &transfers);
}

#[test]
#[ignore = "requires Z3, GCC and Node"]
fn shared_source_builds_and_runs_both_targets() {
    let temp = tempfile::tempdir().unwrap();
    for (name, source, baseline, inputs, js, expected) in [
        (
            "transfer",
            "examples/transfer.proof",
            "examples/transfer.contracts.json",
            "1 18446744073709551615 0 7 1\n2 8 18446744073709551615 1 1\n",
            "import {debit, credit} from './program.mjs'; console.log(String(debit(18446744073709551615n,0n,7n,true))); console.log(String(credit(8n,18446744073709551615n,1n,true)));",
            "18446744073709551608\n18446744073709551615\n",
        ),
        (
            "search",
            "examples/browser-search/transitions.vts",
            "examples/browser-search/transitions.contracts.json",
            "0 18446744073709551615 0\n2 18446744073709551615 0\n",
            "import {startSearch} from './program.mjs'; const s=startSearch({epoch:18446744073709551615n,active:false}); console.log(String(s.epoch)); console.log(Number(s.accepted));",
            "18446744073709551615\n0\n",
        ),
    ] {
        let out = temp.path().join(name);
        let run = build(source, baseline, &out);
        assert!(run.status.success(), "{run:?}");
        let report: Value = serde_json::from_slice(&run.stdout).unwrap();
        assert_eq!(report["source_proof"]["status"], "passed");
        assert_eq!(report["executables_validated"], false);
        for (target, path, backend) in [
            ("native", "program", "c"),
            ("web", "program.mjs", "javascript"),
        ] {
            let artifact = report["artifacts"]
                .as_array()
                .unwrap()
                .iter()
                .find(|a| a["target"] == target)
                .unwrap();
            assert_eq!(artifact["path"], path);
            assert_eq!(artifact["backend"], backend);
            assert_eq!(
                artifact["sha256"],
                gilt::baseline::hash(fs::read(out.join(path)).unwrap())
            );
            assert_eq!(artifact["execution"], "not-run");
            assert_eq!(artifact["translation_validation"], "not-run");
        }
        let mut child = Command::new(out.join("program"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(inputs.as_bytes())
            .unwrap();
        let native = child.wait_with_output().unwrap();
        assert!(native.status.success());
        assert_eq!(native.stdout, expected.as_bytes());
        let node = Command::new("node")
            .current_dir(&out)
            .args(["--input-type=module", "-e", js])
            .output()
            .unwrap();
        assert!(node.status.success(), "{node:?}");
        assert_eq!(node.stdout, native.stdout);
        assert!(!build(source, baseline, &out).status.success());
    }
    let bad = temp.path().join("bad.proof");
    fs::write(
        &bad,
        include_str!("../examples/transfer.proof").replace(
            "if can_transfer(sender, recipient, amount, authorized) { (sender - amount) }",
            "if false { (sender - amount) }",
        ),
    )
    .unwrap();
    let out = temp.path().join("rejected");
    let run = build(
        bad.to_str().unwrap(),
        "examples/transfer.contracts.json",
        &out,
    );
    assert!(!run.status.success());
    assert!(!out.exists());
    let report: Value = serde_json::from_slice(&run.stdout).unwrap();
    assert!(
        report["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["branch"]["condition"] == false)
    );
}

#[test]
#[ignore = "requires Z3, GCC and Node"]
fn shared_division_truncates_toward_zero() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("divide.gilt");
    let baseline = temp.path().join("trusted.json");
    let text = "fn half(x: u8) -> u8 ensures result == x / 2; ensures (0 - x) / 2 == 0 - result; ensures (0 - x) % 2 == 0 - (x % 2); { x / 2 }";
    fs::write(&source, text).unwrap();
    let program = gilt::syntax::parse(text).unwrap();
    fs::write(
        &baseline,
        serde_json::to_vec(&gilt::baseline::snapshot(&program)).unwrap(),
    )
    .unwrap();
    let out = temp.path().join("out");
    let run = build(source.to_str().unwrap(), baseline.to_str().unwrap(), &out);
    assert!(run.status.success(), "{run:?}");
    let run = Command::new("node").current_dir(out).args(["--input-type=module", "-e",
        "import {half} from './program.mjs'; for(let x=0;x<256;x++) if(half(x)!==Math.floor(x/2)) throw Error(x);"
    ]).output().unwrap();
    assert!(run.status.success(), "{run:?}");
}
