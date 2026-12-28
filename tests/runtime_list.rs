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
