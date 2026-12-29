use gilt::{engine, syntax, web};
use std::{fs, path::Path, process::Command};

fn node(dir: &Path, script: &str) {
    let result = Command::new("node")
        .current_dir(dir)
        .args(["--input-type=module", "-e", script])
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
}

#[test]
#[ignore = "requires Z3 and Node"]
fn verified_label_and_browser_binding_share_scalar_boundaries() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("label.gilt"),
        "fn clip(s: string, start: u64, n: u64) -> string
            requires start + n <= s.scalar_count;
            ensures result.scalar_count == n;
         { s.slice(start, n) }",
    )
    .unwrap();
    fs::write(dir.path().join("bindings.gilt"), "string part = slice;").unwrap();
    for args in [
        "baseline label.gilt --out reviewed.json",
        "build label.gilt --baseline reviewed.json --target web --view bindings.gilt --out app",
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
        import {clip, part} from './app/program.mjs';
        import assert from 'node:assert/strict';
        const text = '😀<e\u0301>\0';
        assert.equal(clip(text, 1n, 5n), '<e\u0301>\0');
        assert.equal(part(text, 1n, 6n), '<e\u0301>\0');
        assert.throws(() => clip(text, 1n, 6n), /precondition/);
        assert.throws(() => clip('\ud800', 0n, 0n), TypeError);
        "#,
    );
}

#[test]
#[ignore = "requires Node"]
fn javascript_preserves_scalar_strings_and_rejects_malformed_arguments() {
    let mut program = syntax::parse(
        r#"
        fn echo(s: string) -> string ensures result == s; { s }
        fn suffix(s: string) -> string { echo(s) + "\0\"\\😀" }
        fn same(a: string, b: string) -> bool { a == b }
        fn count(s: string) -> u64 { s.scalar_count }
        fn bytes(s: string) -> u64 { s.utf8_bytes }
        fn cut(s: string, start: u64, n: u64) -> string { s.slice(start, n) }
        "#,
    )
    .unwrap();
    engine::typecheck(&mut program).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let module = web::emit_runtime(&program).unwrap();
    fs::write(dir.path().join("program.mjs"), module).unwrap();
    node(
        dir.path(),
        r#"
        import * as p from './program.mjs';
        import assert from 'node:assert/strict';
        for (const s of ['', '\0', 'a\0b', '😀', 'e\u0301', '<b>&amp;</b>', '温😀\0é']) {
            assert.equal(p.echo(s), s);
            assert.equal(p.suffix(s), s + '\0"\\😀');
            assert.equal(p.count(s), BigInt([...s].length));
            assert.equal(p.bytes(s), BigInt(Buffer.byteLength(s)));
            assert.equal(p.same(s,s), true);
        }
        assert.equal(p.same('é','e\u0301'), false);
        for (const s of ['\ud800', '\udfff', 'a\ud800b', '😀\udc00', 0, null, {}])
            assert.throws(() => p.echo(s), TypeError);
        const label = '😀e\u0301\0!';
        assert.equal(p.cut(label, 0n, 1n), '😀');
        assert.equal(p.cut(label, 1n, 3n), 'e\u0301\0');
        assert.equal(p.cut(label, 5n, 0n), '');
        assert.equal(p.cut('', 0n, 0n), '');
        for (const [start,n] of [[5n,1n], [6n,0n], [1n,18446744073709551615n]])
            assert.throws(() => p.cut(label, start, n), RangeError);
        for (const x of [1, -1n, 18446744073709551616n])
            assert.throws(() => p.cut(label, x, 0n), TypeError);
        "#,
    );
}
