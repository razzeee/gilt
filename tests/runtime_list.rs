use std::{fmt::Write, fs, process::Command};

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
fn list_slices_require_the_same_element_type_on_every_path() {
    for body in [
        "slice s = if arg(1) { a[0,1] } else { b[0,1] } {}",
        "slice s = if arg(1) { raw[0,1] } else { a[0,1] } {}",
        "slice s = a[0,1] { if arg(1) { s = b[0,1]; } }",
        "slice s = raw[0,1] { s = if arg(1) { a[0,1] } else { a[1,1] }; }",
        "slice s = a[0,1] { slice t = if arg(1) { s[0,1] } else { raw[0,1] } {} }",
    ] {
        let error = gilt::runtime::emit(&format!(
            "program {{
                record Item {{ count: u8 }} record Other {{ count: u8 }}
                budget(8); bytes raw[1]; list<Item> a[2] {{ list<Other> b[1] {{
                    {body}
                }} }}
            }}"
        ))
        .unwrap_err();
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
