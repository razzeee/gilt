#![cfg(target_os = "linux")]

use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn tree() -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    for (name, deps, source) in [
        (
            "app",
            "middle",
            "program { import middle.math.answer; print(answer(40)); }",
        ),
        (
            "middle",
            "base",
            "import base.math.inc; fn answer(x:u8)->u8 { inc(inc(x)) }",
        ),
        (
            "base",
            "",
            "fn inc(x:u8)->u8 { bump(x) } fn bump(x:u8)->u8 { x+1 }",
        ),
    ] {
        let dir = temp.path().join(name);
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(dir.join("src/math.gilt"), source).unwrap();
        let dependencies = if deps.is_empty() {
            json!([])
        } else {
            json!([{"name":deps,"path":format!("../{deps}")}])
        };
        let symbol = if name == "base" { "inc" } else { "answer" };
        let manifest = json!({"edition":1,"sources":["src"],"verify":{"contracts":"contracts.json","proof":"required"},
            "package":{"name":name,"version":"1.0.0","exports":[{"module":"math","symbols":[symbol]}]},
            "dependencies":dependencies});
        fs::write(dir.join("gilt.json"), manifest.to_string()).unwrap();
    }
    temp
}

fn invoke(root: &Path, args: &[&str], success: bool) -> String {
    let result = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(root.join("app"))
        .args(["runtime", "src/math.gilt"])
        .args(args)
        .output()
        .unwrap();
    assert_eq!(result.status.success(), success, "{result:?}");
    String::from_utf8(if success {
        result.stdout
    } else {
        result.stderr
    })
    .unwrap()
}

fn report(root: &Path, args: &[&str]) -> Value {
    serde_json::from_str(&invoke(root, args, true)).unwrap()
}

#[test]
fn check_arguments_and_record_legacy_output() {
    let temp = tree();
    let root = temp.path();
    fs::write(root.join("base/src/math.gilt"), "fn inc(x:u8)->u8 { x }").unwrap();
    fs::write(
        root.join("middle/src/math.gilt"),
        "import base.math.inc; fn answer(x:u8,y:u8)->u8 { inc(x)+y }",
    )
    .unwrap();
    fs::write(
        root.join("app/src/math.gilt"),
        "program { import middle.math.answer; print(answer(arg(1),2)); }",
    )
    .unwrap();
    let build = report(root, &["--out", "app"]);
    assert_eq!(build["required_services"], json!(["stdout"]));
    for (n, success) in [("40", true), ("254", false), ("256", false)] {
        let run = Command::new(root.join("app/app/program"))
            .arg(n)
            .output()
            .unwrap();
        assert_eq!(run.status.success(), success, "{run:?}");
        if success {
            assert_eq!(run.stdout, b"42\n");
        }
    }
}

#[test]
fn runtime_block_exchanges_bytes_and_status_without_capturing_locals() {
    let temp = tree();
    let root = temp.path();
    fs::write(
        root.join("middle/src/math.gilt"),
        "import std.v1.output; import base.math.inc;
        runtime answer(input, dest, progress) {
            let temp = inc(input[0]);
            dest[0] = temp;
            progress = 1;
            output.print(temp);
        }",
    )
    .unwrap();
    fs::write(
        root.join("app/src/math.gilt"),
        "program { import middle.math.answer;
        bytes a[1]; bytes b[1]; a[0]=41; let count=0; let temp=9;
        answer(a,b,count); assert(count==1); assert(b[0]==42); assert(temp==9);
    }",
    )
    .unwrap();
    let build = report(root, &["--out", "app"]);
    assert_eq!(build["imports"], json!(["std.v1.output"]));
    assert_eq!(build["required_services"], json!(["stdout"]));
    let run = Command::new(root.join("app/app/program")).output().unwrap();
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"42\n");
    fs::write(
        root.join("middle/src/math.gilt"),
        "runtime answer(input,dest,progress) { progress=temp; }",
    )
    .unwrap();
    assert!(invoke(root, &["--check"], false).contains("temp"));
}

#[test]
fn package_borrows_a_store_owner_and_reports_progress() {
    let temp = tree();
    let root = temp.path();
    fs::write(
        root.join("middle/src/math.gilt"),
        "import std.v1.store;
        runtime answer(owner, data, ok, written) {
            let result = store.append(owner, data, 0, 2);
            ok = result.ok;
            written = result.count;
        }",
    )
    .unwrap();
    fs::write(
        root.join("app/src/math.gilt"),
        "program {
        import middle.math.answer;
        import std.v1.store;
        import std.v1.stream;
        let frame = store.create(4);
        bytes input[2]; input[0]=255; input[1]=0;
        let success=0; let n=0;
        answer(frame,input,success,n); assert(success && n==2);
        answer(frame,input,success,n); assert(success && n==4);
        let sealed=store.seal(frame); assert(sealed.ok);
        let sent=stream.write(frame,0,n); assert(sent.ok);
        let released=store.release(frame); assert(released.ok);
    }",
    )
    .unwrap();
    let build = report(root, &["--out", "app"]);
    assert_eq!(build["imports"], json!(["std.v1.store", "std.v1.stream"]));
    let run = Command::new(root.join("app/app/program")).output().unwrap();
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, [255, 0, 255, 0]);
}

#[test]
fn reserve_package_names_until_the_graph_is_complete() {
    let temp = tree();
    let root = temp.path();
    let edit = |name: &str, change: fn(&mut Value)| {
        let file = root.join(name).join("gilt.json");
        let mut m = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        change(&mut m);
        fs::write(file, m.to_string()).unwrap();
    };
    edit("base", |m| m["package"]["name"] = json!("middle"));
    edit("middle", |m| m["dependencies"][0]["name"] = json!("middle"));
    fs::write(
        root.join("middle/src/math.gilt"),
        "import middle.math.inc; fn answer(x:u8)->u8 { inc(x) }",
    )
    .unwrap();
    let error = invoke(root, &["--out", "bad"], false);
    assert!(
        error.contains("duplicate package name") && error.contains("../base"),
        "{error}"
    );
    assert!(!root.join("app/bad").exists());
    edit("middle", |m| {
        m["dependencies"][0]["path"] = json!("../middle")
    });
    assert!(invoke(root, &["--check"], false).contains("cycle"));
}

#[test]
fn diamond_links_one_shared_package() {
    let temp = tree();
    let root = temp.path();
    fs::create_dir_all(root.join("other/src")).unwrap();
    fs::copy(
        root.join("middle/src/math.gilt"),
        root.join("other/src/math.gilt"),
    )
    .unwrap();
    let manifest = fs::read_to_string(root.join("middle/gilt.json")).unwrap();
    fs::write(
        root.join("other/gilt.json"),
        manifest.replace("middle", "other"),
    )
    .unwrap();
    let path = root.join("app/gilt.json");
    let mut m: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    m["dependencies"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"other","path":"../other"}));
    fs::write(path, m.to_string()).unwrap();
    let build = report(root, &["--out", "diamond"]);
    assert_eq!(
        build["dependency_graph"]["packages"]
            .as_object()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        Command::new(root.join("app/diamond/program"))
            .output()
            .unwrap()
            .stdout,
        b"42\n"
    );
}

#[test]
fn legacy_module_requires_rename_even_beside_current_source() {
    let temp = tree();
    let root = temp.path();
    let file = root.join("base/src/math.gilt");
    fs::copy(&file, file.with_extension("proof")).unwrap();
    for collision in [true, false] {
        if !collision {
            fs::remove_file(&file).unwrap();
        }
        let error = invoke(root, &["--check"], false);
        for expected in ["base/src/math.proof", "rename", "base/src/math.gilt"] {
            assert!(error.contains(expected), "{error}");
        }
    }
}

#[test]
fn diagnostic_locations_refer_to_original_imports_and_function_bodies() {
    let temp = tree();
    let root = temp.path();
    let app = root.join("app/src/math.gilt");
    let module = root.join("middle/src/math.gilt");
    let source =
        "program { import middle.math.answer; import std.v1.typo; let x=0; print(answer(x)); }";
    fs::write(&app, source).unwrap();
    let error = invoke(root, &["--check"], false);
    assert!(error.contains("import std.v1.typo at byte 37"), "{error}");
    fs::write(
        &app,
        "program { import middle.math.answer; let x=0; answer(x); }",
    )
    .unwrap();
    fs::write(
        &module,
        "import base.math.inc; import std.v1.typo; runtime answer(x) { x=1; }",
    )
    .unwrap();
    let error = invoke(root, &["--check"], false);
    assert!(
        error.contains("src/math.gilt") && error.contains("import std.v1.typo at byte 22"),
        "{error}"
    );
    let broken =
        "import base.math.inc;\nfn helper(x:u8)->u8 { inc(x) }\nfn answer(x:u8)->u8 { x + }";
    fs::write(&module, broken).unwrap();
    let error = invoke(root, &["--check"], false);
    let at = broken.rfind('}').unwrap();
    assert!(
        error.contains(&format!("bytes {at}..{} `}}`", at + 1)),
        "{error}"
    );
}

#[test]
fn diagnose_local_declarations_before_publication() {
    for (deps, source, problem) in [
        (json!([]), "import base.math.inc;", "undeclared dependency"),
        (
            json!([{"name":"base","path":"../base"}]),
            "import base.math.bump;",
            "private or missing",
        ),
        (
            json!([{"name":"base","path":"../base"},{"name":"base","path":"../base"}]),
            "",
            "duplicate dependency",
        ),
        (json!([{"name":"app","path":"../app"}]), "", "cycle"),
        (json!([{"name":"base","path":"../missing"}]), "", "missing"),
    ] {
        let temp = tree();
        let root = temp.path();
        let path = root.join("middle/gilt.json");
        let mut m: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        m["dependencies"] = deps;
        fs::write(path, m.to_string()).unwrap();
        fs::write(
            root.join("middle/src/math.gilt"),
            format!("{source} fn answer(x:u8)->u8 {{ x }}"),
        )
        .unwrap();
        let error = invoke(root, &["--out", "bad"], false);
        assert!(
            error.contains(problem) && error.contains("middle") && error.contains("gilt.json"),
            "{error}"
        );
        assert!(!root.join("app/bad").exists());
    }
    let temp = tree();
    fs::remove_file(temp.path().join("base/src/math.gilt")).unwrap();
    let error = invoke(temp.path(), &["--check"], false);
    for location in ["middle", "base", "package.exports", "math.gilt"] {
        assert!(error.contains(location), "{error}");
    }
}

#[test]
fn unsupported_routes_do_not_publish() {
    let temp = tree();
    for args in [
        &["--verify", "--out", "bad"][..],
        &["--backend", "direct", "--out", "bad"],
        &["--emit", "module", "--out", "bad"],
        &["--emit", "sharedlib", "--out", "bad"],
    ] {
        assert!(invoke(temp.path(), args, false).contains("Linux native C runtime"));
        assert!(!temp.path().join("app/bad").exists());
    }
}

#[test]
fn import_transitive_public_function() {
    let temp = tree();
    let root = temp.path();
    let manifest = root.join("base/gilt.json");
    let mut m: Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    m["scripts"] = json!({"build":"touch ../ran"});
    fs::write(manifest, m.to_string()).unwrap();
    let check = report(root, &["--check"]);
    let build = report(root, &["--out", "first"]);
    assert_eq!(check["dependency_graph"], build["dependency_graph"]);
    assert_eq!(
        build["dependency_graph"]["packages"]
            .as_object()
            .unwrap()
            .len(),
        2
    );
    let run = Command::new(root.join("app/first/program"))
        .output()
        .unwrap();
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"42\n");
    assert!(!root.join("ran").exists());
    let moved = tempfile::tempdir().unwrap();
    let new = moved.path().join("moved");
    fs::rename(root, &new).unwrap();
    let reviewed = report(&new, &["--review", "first/build.json", "--out", "second"]);
    assert_eq!(reviewed["dependency_graph"], build["dependency_graph"]);
    assert_eq!(
        Command::new(new.join("app/second/program"))
            .output()
            .unwrap()
            .stdout,
        b"42\n"
    );
    let review = fs::read(new.join("app/first/build.json")).unwrap();
    let program = fs::read(new.join("app/first/program")).unwrap();
    let file = new.join("base/src/math.gilt");
    fs::write(&file, "fn inc(x:u8)->u8 { x+2 }").unwrap();
    assert_ne!(
        report(&new, &["--check"])["dependency_graph"]["sha256"],
        check["dependency_graph"]["sha256"]
    );
    assert!(
        invoke(
            &new,
            &["--review", "first/build.json", "--out", "third"],
            false
        )
        .contains("review mismatch in dependency_graph")
    );
    assert!(!new.join("app/third").exists());
    assert_eq!(review, fs::read(new.join("app/first/build.json")).unwrap());
    assert_eq!(program, fs::read(new.join("app/first/program")).unwrap());
    fs::write(file, "fn inc(x:u8)->bool { true }").unwrap();
    assert!(invoke(&new, &["--check"], false).contains("middle"));
}
