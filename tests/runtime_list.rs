use std::{fmt::Write, fs, process::Command};

fn exchange(app: &tempfile::TempDir, input: &[u8]) -> Vec<u8> {
    exchange_program(app.path().join("list"), input)
}

fn exchange_program(program: std::path::PathBuf, input: &[u8]) -> Vec<u8> {
    use std::{io::Write, process::Stdio};
    let mut child = Command::new(program)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    output.stdout
}

fn frame(rows: &[&[(u64, u8)]]) -> Vec<u8> {
    let mut data = b"GL1:Item{sku:8,count:1}\n".to_vec();
    data.extend((rows.len() as u64).to_le_bytes());
    for row in rows {
        data.extend((row.len() as u64).to_le_bytes());
    }
    for row in rows {
        for &(sku, count) in *row {
            data.extend(sku.to_le_bytes());
            data.push(count);
        }
    }
    data
}

#[test]
fn rebuilding_after_a_layout_edit_matches_a_clean_host_frame() {
    let original = "program {
        record Item { sku: u64, count: u8 }
        budget(9); list<Item> rows[1] {
            append(rows,Item { sku: 500, count: 7 }) { write_lists(rows); } else { return; }
        }
    }";
    let edited = original.replace("sku: u64, count: u8", "count: u8, sku: u64");
    let build_frame = |dir: &tempfile::TempDir, source: &str, out: &str| {
        fs::write(dir.path().join("app.gilt"), source).unwrap();
        let result = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir.path())
            .args(["runtime", "app.gilt", "--backend", "c", "--out", out])
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        exchange_program(dir.path().join(out).join("program"), &[])
    };
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(build_frame(&dir, original, "before"), frame(&[&[(500, 7)]]));
    let rebuilt = build_frame(&dir, &edited, "after");
    let clean = build_frame(&tempfile::tempdir().unwrap(), &edited, "after");
    let mut expected = b"GL1:Item{count:1,sku:8}\n".to_vec();
    expected.extend(1u64.to_le_bytes());
    expected.extend(1u64.to_le_bytes());
    expected.push(7);
    expected.extend(500u64.to_le_bytes());
    assert_eq!(clean, expected);
    assert_eq!(rebuilt, clean);
}

#[test]
fn host_exchanges_ordered_lists_with_empty_and_full_rows() {
    let app = build(include_str!("../examples/inventory-lists.gilt"), &[]);
    let full = [(500, 0), (u64::MAX, 255)];
    for first in [&full[..], &[]] {
        let second = &[(300, 7)];
        assert_eq!(
            exchange(&app, &frame(&[first, second])),
            frame(&[second, first])
        );
    }
}

#[test]
fn host_reads_an_edit_to_decoded_fields() {
    let app = build(
        "program {
            record Item { sku: u64, count: u8 }
            budget(27);
            list<Item> a[2] { list<Item> b[1] {
                read_lists(a,b) {
                    assert(len(a)==2 && len(b)==1);
                    assert(a[0].sku==72623859790382856 && a[0].count==7);
                    assert(a[1].sku==500 && a[1].count==255);
                    assert(b[0].sku==300 && b[0].count==0);
                    replace(a,0,Item { sku: a[0].sku, count: a[0].count+1 }) {
                        write_lists(a,b);
                    } else { return; }
                } else { return; }
            } }
        }",
        &[],
    );
    let sku = 0x0102_0304_0506_0708;
    let input = frame(&[&[(sku, 7), (500, 255)], &[(300, 0)]]);
    let expected = frame(&[&[(sku, 8), (500, 255)], &[(300, 0)]]);
    assert_eq!(exchange(&app, &input), expected);
}

const REPLACE_ROWS: &str = "program {
    record Item { sku: u64, count: u8 }
    budget(36);
    list<Item> a[18446744073709551615] { list<Item> b[1] {
        append(a,Item { sku: 1, count: 2 }) {} else { return; }
        append(b,Item { sku: 3, count: 4 }) {} else { return; }
        read_lists(a,b) { print(1); } else {
            print(0);
            assert(len(a)==1 && len(b)==1 && capacity(a)==1 && capacity(b)==1);
        }
        buffer spare[18,18] { write_lists(a,b); } else { return; }
    } }
    buffer all[36,36] {} else { assert(0); }
}";

#[test]
fn rejected_frames_preserve_both_owners_and_their_budget() {
    let app = build(REPLACE_ROWS, &[]);
    let old = [b"0\n".as_slice(), &frame(&[&[(1, 2)], &[(3, 4)]])].concat();
    let input = frame(&[&[(5, 6)], &[(7, 8)]]);
    assert_eq!(exchange(&app, &input), [b"1\n".as_slice(), &input].concat());
    let mut overflow = input.clone();
    let first = b"GL1:Item{sku:8,count:1}\n".len() + 8;
    overflow[first..first + 8].copy_from_slice(&u64::MAX.to_le_bytes());
    let mut invalid = vec![
        overflow,
        frame(&[&[]]),
        frame(&[&[], &[(1, 1), (2, 2)]]),
        frame(&[&[(1, 1), (2, 2)], &[(3, 3)]]),
        input[..input.len() - 1].to_vec(),
        [input.as_slice(), &[0]].concat(),
    ];
    for offset in [2, 4, 13] {
        let mut corrupt = input.clone();
        corrupt[offset] ^= 1;
        invalid.push(corrupt);
    }
    for bytes in invalid {
        assert_eq!(exchange(&app, &bytes), old, "{bytes:?}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn second_row_allocation_failure_frees_the_first_before_else() {
    let dir = tempfile::tempdir().unwrap();
    let allocator = dir.path().join("allocator.c");
    fs::write(
        &allocator,
        "
        #include <stdlib.h>
        void *__real_calloc(size_t,size_t);
        void __real_free(void *);
        enum { FIRST_ROW=3, SECOND_ROW, RETRY };
        static int calls, retried;
        static void *pending;
        static void check_retry(void) {
            if (!retried) abort();
        }
        void *__wrap_calloc(size_t n,size_t width) {
            if (++calls==1 && atexit(check_retry)) abort();
            if (calls==SECOND_ROW) {
                if (!pending || n!=1 || width!=9) abort();
                return NULL;
            }
            if (calls==RETRY) {
                if (pending || n!=18 || width!=1) abort();
                retried=1;
            }
            void *p=__real_calloc(n,width);
            if (calls==FIRST_ROW) {
                if (!p || n!=1 || width!=9) abort();
                pending=p;
            }
            return p;
        }
        void __wrap_free(void *p) {
            if (p==pending) pending=NULL;
            __real_free(p);
        }
    ",
    )
    .unwrap();
    let app = build(
        REPLACE_ROWS,
        &[allocator.to_str().unwrap(), "-Wl,--wrap=calloc,--wrap=free"],
    );
    assert_eq!(
        exchange(&app, &frame(&[&[(5, 6)], &[(7, 8)]])),
        [b"0\n".as_slice(), &frame(&[&[(1, 2)], &[(3, 4)]])].concat()
    );
}

#[test]
fn list_exchange_errors_point_to_the_invalid_token() {
    for (body, token, message) in [
        ("read_lists() {} else {}", ")", "buffer owner"),
        ("write_lists();", ")", "buffer owner"),
        ("read_lists(a) {} return;", "return", "expected `else`"),
        ("read_lists(a,a) {} else {}", "a", "distinct"),
        ("write_lists(a,b);", "b", "same record type"),
        ("write_lists(a,m);", "m", "typed list owner"),
        ("let c = move(a); write_lists(a);", "a", "moved at byte"),
        (
            "scope { read_lists(a) {} else {} }",
            "read_lists",
            "serial execution",
        ),
        (
            "scope { write_lists(a); }",
            "write_lists",
            "serial execution",
        ),
        (
            "files(1,2) { read_lists(a) {} else {} }",
            "read_lists",
            "serial execution",
        ),
        (
            "files(1,2) { write_lists(a); }",
            "write_lists",
            "serial execution",
        ),
        (
            "slice shared s = a[0,1] { read_lists(a) {} else {} print(s[0].n); }",
            "a",
            "cannot resize",
        ),
        (
            "slice s = a[0,1] { write_lists(a); print(s[0].n); }",
            "a",
            "cannot read",
        ),
    ] {
        let source = format!(
            "program {{ record A {{ n: u8 }} record B {{ n: u8 }}
            budget(8); list<A> a[1] {{ list<B> b[1] {{ map<A> m[1] by n {{ {body} }} }} }} }}"
        );
        let error = gilt::runtime::emit(&source).unwrap_err();
        assert!(error.message.contains(message), "{body}: {error:?}");
        let start = source.rfind(token).unwrap();
        assert_eq!(
            (error.start, error.end),
            (start, start + token.len()),
            "{body}"
        );
    }
}

#[test]
fn unsupported_targets_highlight_the_first_list_operation() {
    for (body, op) in [
        ("read_lists(a) { write_lists(a); } else {}", "read_lists"),
        ("write_lists(a);", "write_lists"),
    ] {
        let source = format!(
            "program {{ record Item {{ n: u8 }} budget(1); list<Item> a[1] {{ {body} }} }}"
        );
        let error = gilt::runtime::unsupported_output(&source, "module").unwrap();
        assert_eq!(error.code, "runtime-target");
        assert_eq!(&source[error.start..error.end], op);
    }
}

#[test]
fn unsupported_list_exports_publish_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("app");
    let unsupported = "cannot exchange nested lists";
    for (flags, message) in [
        (&["--emit", "module"][..], unsupported),
        (&["--emit", "sharedlib"][..], unsupported),
        (&["--backend", "direct"][..], unsupported),
        (&["--verify"][..], "runtime-proof"),
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_gilt"))
            .args(["runtime", "examples/inventory-lists.gilt"])
            .args(flags)
            .arg("--out")
            .arg(&out)
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(1), "{result:?}");
        assert!(
            String::from_utf8_lossy(&result.stdout).contains(message),
            "{result:?}"
        );
        assert!(!out.exists());
    }
    assert_eq!(
        gilt::runtime::verify(include_str!("../examples/inventory-lists.gilt"))
            .unwrap_err()
            .code,
        "runtime-proof"
    );
}

#[test]
fn inventory_reports_every_entry_after_each_request() {
    let requests = [
        ("lookup", 2, 0),
        ("add", 10, 0),
        ("lookup", 10, 0),
        ("add", 10, 99),
        ("add", 2, 254),
        ("add", 3, 256),
        ("add", u64::MAX, 42),
        ("add", 0, 5),
        ("increase", 2, 1),
        ("increase", 2, 1),
        ("decrease", 10, 1),
        ("decrease", 2, 255),
        ("increase", 10, 7),
        ("increase", 10, u64::MAX),
        ("decrease", 10, 8),
        ("lookup", 1, 0),
        ("increase", 1, 4),
        ("decrease", 1, 1),
        ("remove", 1, 0),
        ("remove", 10, 0),
        ("add", 0, 5),
        ("remove", 2, 0),
        ("remove", u64::MAX, 0),
        ("remove", 0, 0),
    ];
    let mut args = vec![requests.len().to_string()];
    let mut stock = std::collections::BTreeMap::<u64, u8>::new();
    let mut expected = String::new();
    let mut capacity = 0;
    for (op, key, amount) in requests {
        args.extend([op.to_string(), key.to_string(), amount.to_string()]);
        let result = match (op, stock.get(&key).copied()) {
            ("add", Some(_)) => "duplicate".into(),
            ("add", None) if stock.len() == 3 => "full".into(),
            ("add", None) => match u8::try_from(amount) {
                Ok(count) => {
                    stock.insert(key, count);
                    "added".into()
                }
                Err(_) => "overflow".into(),
            },
            (_, None) => "missing".into(),
            ("lookup", Some(count)) => count.to_string(),
            ("remove", Some(_)) => {
                stock.remove(&key);
                "removed".into()
            }
            (_, Some(count)) => {
                let delta = i128::from(amount);
                let next = i128::from(count) + if op == "increase" { delta } else { -delta };
                match u8::try_from(next) {
                    Ok(value) => {
                        stock.insert(key, value);
                        "adjusted".into()
                    }
                    Err(_) if next < 0 => "underflow".into(),
                    Err(_) => "overflow".into(),
                }
            }
        };
        capacity = capacity.max(stock.len());
        write!(expected, "{result} {capacity}").unwrap();
        for (sku, count) in &stock {
            write!(expected, " {sku}:{count}").unwrap();
        }
        expected.push('\n');
    }
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let output = run(include_str!("../examples/inventory.gilt"), &args);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
}

#[test]
fn map_orders_exact_keys_by_unicode_scalar() {
    let output = run(include_str!("../examples/inventory-labels.gilt"), &[]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        output.stdout,
        "e: 1\ne\0z: 2\ne\u{301}: 3\né: 4\n\u{e000}: 5\n😀: 6\n".as_bytes()
    );
}

#[test]
fn string_map_edits_match_complete_decoded_keys() {
    let output = run(
        r#"program {
            record Item { label: string, count: u8 }
            budget(63);
            map<Item> stock[4] by label {
                insert(stock, Item { label: "a\0b", count: 7 }) {} else { return; }
                insert(stock, Item { label: "a\0a", count: 0 }) {} else { return; }
                insert(stock, Item { label: "", count: 2 }) {} else { return; }
                insert(stock, Item { label: "a\u{0}a", count: 9 }) { return; } else {}
                lookup(stock, "a") as item { return; } else {}
                lookup(stock, stock[1].label) as item { print(item.count); } else { return; }
                replace(stock, Item { label: "a\0b", count: 4 }) as old {
                    print(old.count);
                    remove(stock, old.label) as removed {
                        print(removed.count);
                        print(removed.label);
                    } else { return; }
                } else { return; }
                lookup(stock, "a\0b") as item { return; } else {}
                print(stock[0].label);
                print(stock[1].label);
            }
        }"#,
        &[],
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"0\n7\n4\na\0b\n\na\0a\n");
}

#[test]
fn rejected_map_keys_point_to_the_wrong_type_or_value() {
    for (ty, body, token, message) in [
        ("f32", "", "f32", "map key"),
        ("f64", "", "f64", "map key"),
        (
            "string",
            "lookup(m, 42) as x {} else {}",
            "42",
            "string key",
        ),
        (
            "string",
            "remove(m, 17) as x {} else {}",
            "17",
            "string key",
        ),
        (
            "string",
            "insert(m, Item { label: 3 }) {} else {}",
            "3",
            "string key",
        ),
        (
            "u64",
            r#"lookup(m, "x") as x {} else {}"#,
            r#""x""#,
            "integer",
        ),
        ("string", "let n = m[0].label;", "label", "integer"),
    ] {
        let source = format!(
            "program {{ record Item {{ label: {ty} }} budget(8);
             map<Item> m[1] by label {{ {body} }} }}"
        );
        let error = gilt::runtime::emit(&source).unwrap_err();
        assert_eq!(error.start, source.rfind(token).unwrap(), "{error:?}");
        assert_eq!(&source[error.start..error.end], token);
        assert!(error.message.contains(message), "{error:?}");
    }
}

#[test]
fn string_fields_require_selection_as_the_map_key() {
    let source = "program { record Item { label: string, count: u8 }
        budget(9); map<Item> stock[1] by count {} }";
    let error = gilt::runtime::emit(source).unwrap_err();
    assert_eq!(&source[error.start..error.end], "count");
    assert!(error.message.contains("label"), "{error:?}");
}

#[test]
fn map_example_orders_keys_numerically() {
    let output = run(include_str!("../examples/inventory-map.gilt"), &[]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"2: 7\n10: 0\n0\n7\n8\nmissing\n");
}

#[test]
fn example_keeps_insertion_order() {
    let output = run(include_str!("../examples/inventory-list.gilt"), &[]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"500: 0\n300: 8\n300\n");
}

fn run(source: &str, args: &[&str]) -> std::process::Output {
    let dir = build(source, &[]);
    Command::new(dir.path().join("list"))
        .args(args)
        .output()
        .unwrap()
}

fn build(source: &str, flags: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let c = dir.path().join("list.c");
    let exe = dir.path().join("list");
    fs::write(&c, gilt::runtime::emit(source).unwrap()).unwrap();
    assert!(
        Command::new("gcc")
            .arg(c)
            .args(flags)
            .arg("-o")
            .arg(&exe)
            .status()
            .unwrap()
            .success()
    );
    dir
}

#[cfg(target_os = "linux")]
#[test]
fn allocation_refusal_preserves_the_full_sequence_for_retry() {
    let mut source = String::from(
        "program {
        record Item { sku: u64, count: u8 }
        budget(45);
        list<Item> stock[3] { let i = 0;
            append(stock, Item { sku: 500, count: 0 }) {} else { return; }
            append(stock, Item { sku: 20, count: 7 }) {} else { return; }
            append(stock, Item { sku: 1, count: 1 }) { return; } else {}
            assert(capacity(stock) == 2);",
    );
    let mut expected = String::new();
    snapshot(&mut source, &mut expected, &[(500, 0), (20, 7)]);
    source.push_str("append(stock, Item { sku: 1, count: 1 }) {} else { return; }");
    snapshot(&mut source, &mut expected, &[(500, 0), (20, 7), (1, 1)]);
    source.push_str("} }");
    let dir = tempfile::tempdir().unwrap();
    let allocator = dir.path().join("allocator.c");
    fs::write(
        &allocator,
        "#include <stdlib.h>
        void *__real_calloc(size_t,size_t);
        void *__wrap_calloc(size_t n,size_t width) {
            static int refused;
            if (n*width==27 && !refused++) return NULL;
            return __real_calloc(n,width);
        }",
    )
    .unwrap();
    let app = build(&source, &[allocator.to_str().unwrap(), "-Wl,--wrap=calloc"]);
    let output = Command::new(app.path().join("list")).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, expected.as_bytes());
}

#[test]
fn selected_list_slice_reads_the_chosen_range_and_releases_both_lists() {
    let source = "program {
        record Item { count: u8, sku: u64 }
        budget(64); list<Item> a[1] { list<Item> b[2] {
            append(a,Item { count: 1, sku: 500 }) {} else { return; }
            append(b,Item { count: 2, sku: 600 }) {} else { return; }
            append(b,Item { count: 3, sku: 700 }) {} else { return; }
            slice shared s = if arg(1) { a[0,1] } else { b[0,2] } {
                slice shared t = s[arg(2),1] { print(t[0].sku); }
                s = b[1,1];
                print(s[arg(3)].count);
                remove(a,0) {} else { return; }
                remove(b,0) {} else { return; }
                print(b[0].sku);
            }
        } }
    }";
    for (args, expected) in [
        (["1", "0", "0"], "500\n3\n700\n"),
        (["0", "1", "0"], "700\n3\n700\n"),
    ] {
        let output = run(source, &args);
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, expected.as_bytes());
    }
    let output = run(source, &["1", "1", "0"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("slice outside buffer"));
    let output = run(source, &["0", "1", "1"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("index out of range"));
}

#[test]
fn invalid_collection_operations_point_to_the_owner_or_declaration() {
    for (body, token, message) in [
        (
            "list<Item> a[1] {}",
            "list",
            "list creation requires a program budget",
        ),
        (
            "map<Item> a[1] by n {}",
            "map",
            "map creation requires a program budget",
        ),
        (
            "budget(8); files(1,2) { map<Item> a[1] by n {} }",
            "map",
            "map creation requires serial execution",
        ),
        (
            "budget(8); list<Label> a[1] {}",
            "Label",
            "must be the map key",
        ),
        (
            "budget(8); buffer raw[1,1] { lookup(raw,1) } else {}",
            "raw",
            "typed list or map",
        ),
        (
            "budget(8); list<Item> a[1] { lookup(a,1) }",
            "a",
            "typed list",
        ),
        (
            "budget(8); map<Item> a[1] by n { append(a,Item { n: 1 }) }",
            "a",
            "for a map",
        ),
    ] {
        let source = format!(
            "program {{ record Item {{ n: u8 }} record Label {{ label: string }} {body} }}"
        );
        let error = gilt::runtime::emit(&source).unwrap_err();
        assert!(error.message.contains(message), "{error:?}");
        assert_eq!(&source[error.start..error.end], token);
        assert_eq!(error.start, source.rfind(token).unwrap());
    }
}

#[test]
fn list_slices_require_the_same_element_type_on_every_path() {
    for (body, owner) in [
        ("slice s = if arg(1) { a[0,1] } else { b[0,1] } {}", "b"),
        ("slice s = if arg(1) { raw[0,1] } else { a[0,1] } {}", "a"),
        ("slice s = a[0,1] { if arg(1) { s = b[0,1]; } }", "b"),
        (
            "slice s = raw[0,1] { s = if arg(1) { a[0,1] } else { a[1,1] }; }",
            "a",
        ),
        (
            "slice s = a[0,1] { slice t = if arg(1) { s[0,1] } else { raw[0,1] } {} }",
            "raw",
        ),
    ] {
        let source = format!(
            "program {{
                record Item {{ count: u8 }} record Other {{ count: u8 }}
                budget(8); bytes raw[1]; list<Item> a[2] {{ list<Other> b[1] {{
                    {body}
                }} }}
            }}"
        );
        let error = gilt::runtime::emit(&source).unwrap_err();
        assert_eq!(&source[error.start..error.end], owner);
        assert_eq!(error.start, source.rfind(&format!("{owner}[0,1]")).unwrap());
        assert!(
            error.message.contains("same element type"),
            "{body}: {error:?}"
        );
    }
}

#[test]
fn reject_live_view_edits_and_mismatched_items() {
    for (body, message) in [
        (
            "slice shared s = a[0,1] { append(a,Item { count: 1 }) {} else {} print(s[0].count); }",
            "cannot resize `a`",
        ),
        (
            "slice s = a[0,1] { remove(a,0) {} else {} print(s[0].count); }",
            "cannot resize `a`",
        ),
        (
            "slice shared s = a[0,1] { replace(a,0,Item { count: 1 }) {} else {} print(s[0].count); }",
            "cannot write to `a`",
        ),
        (
            "slice shared s = a[0,1] { let b = move(a); print(s[0].count); }",
            "cannot move `a`",
        ),
        ("append(a,Other { count: 1 }) {} else {}", "expected `Item`"),
        (
            "list<Other> b[3] { b = move(a); }",
            "same buffer or list type",
        ),
        ("buffer b = copy(a) {} else {}", "typed list"),
        ("let b = move(a); print(a[0].count);", "moved at byte"),
        ("print(a[0].sku);", "unknown field"),
        ("a[0].count = 3;", "use replace"),
        (
            "slice s = if arg(1) { a[0,1] } else { a[1,1] } { s[0].count = 3; }",
            "use replace",
        ),
        (
            "slice shared s = a[0,1] { list<Item> b[1] { s = b[0,1]; } }",
            "would outlive owner `b`",
        ),
        (
            "list<Item> b[1] { slice shared s = if arg(1) { a[0,1] } else { b[0,1] } {
                slice shared t = s[0,1] { remove(b,0) {} else {} print(t[0].count); }
            } }",
            "cannot resize `b`",
        ),
        (
            "append(a,Item { count: 0, count: 1 }) {} else {}",
            "duplicate field",
        ),
    ] {
        let error = gilt::runtime::emit(&format!(
            "program {{
            record Item {{ count: u8 }} record Other {{ count: u8 }}
            budget(8); list<Item> a[3] {{
                append(a,Item {{ count: 1 }}) {{}} else {{ return; }}
                {body}
            }}
        }}"
        ))
        .unwrap_err();
        assert!(error.message.contains(message), "{body}: {error:?}");
    }
}

#[test]
fn lookup_checks_length_even_with_spare_capacity() {
    for setup in [
        "",
        "append(a,Item { sku: 6 }) {} else { return; } remove(a,0) {} else { return; }",
    ] {
        let output = run(
            &format!(
                "program {{
            record Item {{ sku: u64 }} budget(8); list<Item> a[1] {{
                {setup} print(a[0].sku);
            }}
        }}"
            ),
            &[],
        );
        assert_eq!(output.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&output.stderr).contains("index out of range"));
    }
}

fn snapshot(source: &mut String, expected: &mut String, items: &[(u64, u8)]) {
    source.push_str(
        "print(len(stock)); i = 0;
        while i < len(stock) {
            print(stock[i].sku); print(stock[i].count); i = i + 1;
        }",
    );
    writeln!(expected, "{}", items.len()).unwrap();
    for (sku, count) in items {
        writeln!(expected, "{sku}\n{count}").unwrap();
    }
}

#[test]
fn map_matches_numeric_model_after_every_operation() {
    let mut source = String::from(
        "program {
            record Item { count: u8, sku: u64 }
            budget(45);
            map<Item> stock[3] by sku { let i = 0;",
    );
    let mut expected = String::new();
    let mut model = std::collections::BTreeMap::new();
    for (op, key, value) in [
        ("lookup", 0, 0),
        ("insert", u64::MAX, 1),
        ("insert", 0, 0),
        ("insert", 0, 5),
        ("lookup", 0, 0),
        ("replace", 3, 5),
        ("insert", 2, 255),
        ("insert", 1, 4),
        ("replace", 0, 8),
        ("replace", 2, 256),
        ("lookup", u64::MAX, 0),
        ("remove", 2, 0),
        ("remove", 2, 0),
        ("insert", 1, 256),
        ("insert", 1, 7),
        ("remove", 0, 0),
        ("remove", u64::MAX, 0),
        ("remove", 1, 0),
    ] {
        let item = format!("Item {{ sku: {key}, count: {value} }}");
        let previous = model.get(&key).copied();
        let result = match op {
            "insert" => {
                write!(source, "insert(stock,{item}) {{ print(1); }}").unwrap();
                if model.len() < 3
                    && previous.is_none()
                    && let Ok(count) = u8::try_from(value)
                {
                    model.insert(key, count);
                    Some(1)
                } else {
                    None
                }
            }
            "replace" => {
                write!(
                    source,
                    "replace(stock,{item}) as old {{ print(old.count); }}"
                )
                .unwrap();
                model
                    .get_mut(&key)
                    .and_then(|slot| Some(std::mem::replace(slot, u8::try_from(value).ok()?)))
            }
            "lookup" | "remove" => {
                write!(
                    source,
                    "{op}(stock,{key}) as old {{ assert(old.sku == {key}); print(old.count); }}"
                )
                .unwrap();
                if op == "remove" {
                    model.remove(&key)
                } else {
                    previous
                }
            }
            _ => unreachable!(),
        };
        source.push_str(" else { print(999); }");
        writeln!(expected, "{}", result.map(u64::from).unwrap_or(999)).unwrap();
        let entries: Vec<_> = model.iter().map(|(&k, &v)| (k, v)).collect();
        snapshot(&mut source, &mut expected, &entries);
    }
    source.push_str("} }");
    let output = run(&source, &[]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
}

#[test]
fn map_keeps_its_key_and_protects_live_views_and_snapshots() {
    for (body, message) in [
        (
            "list<Item> b[1] { b = move(a); }",
            "same buffer or list type",
        ),
        ("map<Item> b[1] by count { b = move(a); }", "key field"),
        (
            "append(a,Item { sku: 1, count: 2 }) {} else {}",
            "for a map",
        ),
        (
            "slice shared s = a[0,1] { remove(a,1) as old {} else {} print(s[0].sku); }",
            "cannot resize `a`",
        ),
        (
            "slice shared s = a[0,1] { replace(a,Item { sku: 1, count: 2 }) as old {} else {} print(s[0].sku); }",
            "cannot write to `a`",
        ),
        ("lookup(a,1) as old { old.count = 0; } else {}", "read-only"),
        (
            "lookup(a,1) as old {} else { print(old.count); }",
            "declared variable",
        ),
        (
            "let b = move(a); lookup(a,1) as old {} else {}",
            "moved at byte",
        ),
    ] {
        let error = gilt::runtime::emit(&format!(
            "program {{ record Item {{ sku: u64, count: u8 }} budget(9);
                map<Item> a[1] by sku {{ {body} }} }}"
        ))
        .unwrap_err();
        assert!(error.message.contains(message), "{body}: {error:?}");
    }
}

#[test]
fn moved_map_retains_its_limit_and_recovers_after_budget_refusal() {
    let source = "program {
        record Item { sku: u8, count: u64 }
        budget(27);
        map<Item> stock[2] by sku {
            insert(stock,Item { sku: 10, count: 600 }) {} else { return; }
            let a = move(stock);
            buffer held[1,1] {
                insert(a,Item { sku: 2, count: 4 }) { return; } else {}
                assert(len(a) == 1 && capacity(a) == 1);
                assert(a[0].sku == 10 && a[0].count == 600);
            } else { return; }
            lookup(a,10) as prior {
                insert(a,Item { sku: 2, count: 4 }) {} else { return; }
                remove(a,10) as removed { print(removed.count); } else { return; }
                print(prior.count);
            } else { return; }
            stock = move(a);
            slice shared s = stock[0,1] {
                lookup(stock,2) as item { print(item.count); } else { return; }
                print(s[0].sku);
            }
        }
        buffer all[27,27] { print(27); } else { return; }
    }";
    let output = run(source, &[]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"600\n600\n4\n2\n27\n");
}

#[test]
fn inventory_matches_the_sequence_after_each_edit() {
    let mut source = String::from(
        "program {
        record Item { sku: u64, count: u8 }
        budget(45);
        list<Item> stock[3] { let i = 0;",
    );
    let mut expected = String::new();
    let mut items = Vec::new();
    snapshot(&mut source, &mut expected, &items);
    source.push_str("remove(stock,0) { return; } else {}");
    snapshot(&mut source, &mut expected, &items);
    for (sku, count) in [(300, 0), (u64::MAX, 255), (300, 17)] {
        write!(
            source,
            "append(stock, Item {{ count: {count}, sku: {sku} }}) {{}} else {{ return; }}"
        )
        .unwrap();
        items.push((sku, count));
        snapshot(&mut source, &mut expected, &items);
    }
    source.push_str("replace(stock,0,Item { sku: stock[1].sku, count: 8 }) {} else { return; }");
    items[0] = (u64::MAX, 8);
    snapshot(&mut source, &mut expected, &items);
    for edit in [
        "append(stock,Item { sku: 4, count: 9 })",
        "replace(stock,3,Item { sku: 2, count: 0 })",
        "replace(stock,0,Item { sku: 99, count: 256 })",
        "remove(stock,18446744073709551615)",
    ] {
        write!(source, "{edit} {{ return; }} else {{}}").unwrap();
        snapshot(&mut source, &mut expected, &items);
    }
    for index in [1, 0, 0] {
        write!(
            source,
            "remove(stock,{index}) {{}} else {{ return; }} assert(capacity(stock) == 3);"
        )
        .unwrap();
        items.remove(index);
        snapshot(&mut source, &mut expected, &items);
    }
    source.push_str("} }");
    let output = run(&source, &[]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
}

#[test]
fn growth_charges_both_allocations_and_moves_preserve_limits() {
    let source = "program {
        record Item { sku: u64, count: u8 }
        budget(arg(1));
        list<Item> stock[arg(2)] {
            append(stock, Item { sku: 500, count: 0 }) {} else { print(0); return; }
            let next = move(stock);
            append(next, Item { sku: 1, count: 255 }) { print(2); } else { print(1); }
            stock = move(next);
            print(len(stock)); print(capacity(stock));
            slice shared first = stock[0,1] {
                print(first[0].sku); print(first[0].count);
                remove(stock,0) {} else { return; }
            }
            if len(stock) { print(stock[0].sku); print(stock[0].count); }
        }
        buffer all[arg(1),arg(1)] { print(42); } else { print(99); }
    }";
    let app = build(source, &[]);
    for (args, expected) in [
        (["27", "0"], "0\n"),
        (["8", "2"], "0\n"),
        (["26", "2"], "1\n1\n1\n500\n0\n42\n"),
        (["27", "1"], "1\n1\n1\n500\n0\n42\n"),
        (["27", "2"], "2\n2\n2\n500\n0\n1\n255\n42\n"),
    ] {
        let output = Command::new(app.path().join("list"))
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, expected.as_bytes(), "{args:?}");
    }
}
