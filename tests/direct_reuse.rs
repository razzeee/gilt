#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use serde_json::Value;
use std::{cell::Cell, fs, io::Write, process::Command};

#[test]
#[ignore = "requires Z3"]
fn cached_functions_cross_image_chunks() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let cache = dir.join("cache");
    fs::create_dir(&cache).unwrap();
    let source = dir.join("large.gilt");
    let baseline = dir.join("contracts.json");
    let input = dir.join("input");
    let reviewed = (0..128)
        .map(|i| format!("fn f{i}(x:bool)->bool {{ {}x }}\n", "!".repeat(64)))
        .collect::<String>();
    let contracts = gilt::baseline::snapshot(&gilt::syntax::parse(&reviewed).unwrap());
    fs::write(&baseline, serde_json::to_vec(&contracts).unwrap()).unwrap();
    fs::write(&input, "0 1\n1 0\n64 1\n127 0\n127 1\n").unwrap();
    let build = |text: &str, cached: bool, expect_hits: bool, expected: &[u8]| {
        fs::write(&source, text).unwrap();
        let work = tempfile::tempdir_in(dir).unwrap();
        let out = work.path().join("out");
        let mut command = Command::new(env!("CARGO_BIN_EXE_gilt"));
        command.env_remove("GILT_NATIVE_CACHE");
        if cached {
            command.env("GILT_NATIVE_CACHE", &cache);
        }
        let result = command
            .env("GILT_PROFILE", work.path())
            .arg("build")
            .arg(&source)
            .arg("--baseline")
            .arg(&baseline)
            .args(["--backend", "direct", "--out"])
            .arg(&out)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        if cached {
            let profile = fs::read_dir(work.path())
                .unwrap()
                .flatten()
                .find(|f| f.path().is_file())
                .unwrap();
            let data: Value = serde_json::from_slice(&fs::read(profile.path()).unwrap()).unwrap();
            let counts = &data["measurements"]["counters"];
            let hits = counts["native.functions_reused"].as_u64().unwrap();
            assert_eq!(hits > 0, expect_hits);
            assert_eq!(counts["native.functions_compiled"], 128 - hits);
        }
        let binary = out.join("program");
        let bytes = fs::read(&binary).unwrap();
        assert!(bytes.len() > 2 * 65536);
        let run = Command::new(binary)
            .stdin(fs::File::open(&input).unwrap())
            .output()
            .unwrap();
        assert!(run.status.success());
        assert_eq!(run.stdout, expected);
        let report: Value = serde_json::from_slice(&result.stdout).unwrap();
        (
            bytes,
            result.stderr,
            report["source_proof"]["diagnostics"].clone(),
        )
    };
    let original = b"1\n0\n1\n0\n1\n";
    let clean = build(&reviewed, false, false, original);
    assert_eq!(build(&reviewed, true, false, original), clean);
    assert_eq!(build(&reviewed, true, true, original), clean);
    let edited = reviewed.replacen("{ !", "{ ", 1);
    let changed = b"0\n0\n1\n0\n1\n";
    assert_eq!(
        build(&edited, true, true, changed),
        build(&edited, false, false, changed)
    );
}

#[test]
#[ignore = "requires Z3"]
fn callee_edits_rebuild_transitive_callers_and_recheck_every_proof() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let cache = dir.join("cache");
    fs::create_dir(&cache).unwrap();
    let source = dir.join("calls.gilt");
    let input = dir.join("input");
    fs::write(&input, "0 9\n1 2\n1 0\n").unwrap();
    let reviewed = "
        fn entry(x: u8) -> u8 ensures result <= 10; { positive(wrapper(x)) }
        fn positive(x: u8) -> u8 requires x > 0; ensures result == x; { x }
        fn wrapper(x: u8) -> u8 ensures result <= 10; { value(x) }
        fn value(x: u8) -> u8 ensures result <= 10; { 1 }
    ";
    let signature = reviewed
        .replace("value(x)", "value(x, true)")
        .replace("value(x: u8)", "value(x: u8, flag: bool)");
    let contract = reviewed.replace("<= 10; { 1 }", "== 1; { 1 }");
    let protect = |file: &str, trusted: &str| {
        let path = dir.join(file);
        let baseline = gilt::baseline::snapshot(&gilt::syntax::parse(trusted).unwrap());
        fs::write(&path, serde_json::to_vec(&baseline).unwrap()).unwrap();
        path
    };
    let original = protect("original.json", reviewed);
    let two_args = protect("two-args.json", &signature);
    let exact = protect("exact.json", &contract);
    let check = |text: &str, baseline: &std::path::Path, expected: Result<(usize, u8), &str>| {
        fs::write(&source, text).unwrap();
        let build = |cached: bool| {
            let work = tempfile::tempdir_in(dir).unwrap();
            let out = work.path().join("out");
            let profiles = work.path().join("profiles");
            fs::create_dir(&profiles).unwrap();
            let mut command = Command::new(env!("CARGO_BIN_EXE_gilt"));
            command.env_remove("GILT_NATIVE_CACHE");
            if cached {
                command.env("GILT_NATIVE_CACHE", &cache);
            }
            let result = command
                .env("GILT_PROFILE", &profiles)
                .arg("build")
                .arg(&source)
                .arg("--baseline")
                .arg(baseline)
                .args(["--backend", "direct", "--out"])
                .arg(&out)
                .output()
                .unwrap();
            let report: Value = serde_json::from_slice(&result.stdout).unwrap();
            assert_eq!(result.status.success(), expected.is_ok(), "{report}");
            let binary = if let Ok((hits, value)) = expected {
                let proof = &report["source_proof"];
                assert_eq!(proof["solver_queries"], 8);
                let functions = proof["functions"].as_array().unwrap();
                assert_eq!(functions.len(), 4);
                for function in functions {
                    assert_eq!(function["status"], "verified");
                    assert_eq!(function["non_vacuity"], "sat");
                    assert_eq!(function["counterexample_query"], "unsat");
                }
                if cached {
                    let profile = fs::read_dir(profiles).unwrap().next().unwrap().unwrap();
                    let data: Value =
                        serde_json::from_slice(&fs::read(profile.path()).unwrap()).unwrap();
                    let counts = &data["measurements"]["counters"];
                    assert_eq!(counts["native.functions_reused"], hits, "{text}");
                    assert_eq!(counts["native.functions_compiled"], 4 - hits);
                }
                let path = out.join("program");
                let run = Command::new(&path)
                    .stdin(fs::File::open(&input).unwrap())
                    .output()
                    .unwrap();
                assert_eq!(run.stdout, format!("{value}\n2\n").as_bytes());
                assert_eq!(run.status.code(), Some(4));
                Some(fs::read(path).unwrap())
            } else {
                assert!(!out.exists());
                assert_eq!(
                    report["diagnostics"][0]["code"],
                    expected.unwrap_err(),
                    "{report}"
                );
                None
            };
            let proof = report.get("source_proof").unwrap_or(&report);
            (
                result.status,
                result.stderr,
                proof["diagnostics"].clone(),
                binary,
            )
        };
        assert_eq!(build(true), build(false));
    };
    check(reviewed, &original, Ok((0, 1)));
    check(&reviewed.replace("{ 1 }", "{ 7 }"), &original, Ok((1, 7)));
    check(&signature, &original, Err("contract-changed"));
    check(&signature, &two_args, Ok((1, 1)));
    check(&contract, &original, Err("contract-changed"));
    check(&contract, &exact, Ok((1, 1)));
    check(
        &reviewed.replace("{ 1 }", "{ 0 }"),
        &original,
        Err("precondition"),
    );
    check(reviewed, &original, Ok((4, 1)));
}

#[test]
#[ignore = "requires Z3"]
fn independent_edit_reuses_relocatable_functions_after_proof() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::create_dir(dir.join("cache")).unwrap();
    let source = dir.join("calls.gilt");
    let baseline = dir.join("contracts.json");
    let reviewed = "
        fn choose(x: u8) -> u8 ensures result <= 10; { 1 }
        fn identity(x: u8) -> u8 requires x > 0; ensures result == x; { x }
        fn wrapper(x: u8) -> u8 requires x > 0; ensures result == x; { identity(x) }
        fn guarded(x: u8) -> u8 ensures result == (if x == 0 { 0 } else { 255 / x });
        { if x == 0 { 0 } else { 255 / wrapper(x) } }
    ";
    fs::write(
        &baseline,
        serde_json::to_vec(&gilt::baseline::snapshot(
            &gilt::syntax::parse(reviewed).unwrap(),
        ))
        .unwrap(),
    )
    .unwrap();
    let input = dir.join("input");
    fs::write(&input, "0 255\n1 2\n2 99\n3 0\n3 2\n3 255\n2 0\n").unwrap();
    let budget = Cell::new(1_000_000);
    let other = dir.join("other-gilt");
    let compiler = Cell::new(std::path::Path::new(env!("CARGO_BIN_EXE_gilt")));
    let build = |text: &str, name: &str, cache: Option<usize>| {
        fs::write(&source, text).unwrap();
        let out = dir.join(name);
        let profiles = dir.join(format!("{name}-profiles"));
        fs::create_dir(&profiles).unwrap();
        let mut command = Command::new(compiler.get());
        command.env("GILT_NATIVE_CACHE_BYTES", budget.get().to_string());
        command.env_remove("GILT_NATIVE_CACHE");
        if cache.is_some() {
            command.env("GILT_NATIVE_CACHE", dir.join("cache"));
        }
        let result = command
            .env("GILT_PROFILE", &profiles)
            .arg("build")
            .arg(&source)
            .arg("--baseline")
            .arg(&baseline)
            .args(["--backend", "direct", "--out"])
            .arg(&out)
            .output()
            .unwrap();
        let profile: Value = serde_json::from_slice(
            &fs::read(
                fs::read_dir(profiles)
                    .unwrap()
                    .next()
                    .unwrap()
                    .unwrap()
                    .path(),
            )
            .unwrap(),
        )
        .unwrap();
        let counters = &profile["measurements"]["counters"];
        eprintln!(
            "{name}: {} ns, {} KiB, {} retained bytes, {} hits",
            profile["elapsed_ns"],
            profile["self_peak_rss_kib"],
            counters["native.cache_retained_bytes"],
            counters["native.functions_reused"]
        );
        let report: Value = serde_json::from_slice(&result.stdout).unwrap();
        if result.status.success() {
            let binary = out.join("program");
            let run = Command::new(&binary)
                .stdin(fs::File::open(&input).unwrap())
                .output()
                .unwrap();
            let expected = if text == reviewed { 1 } else { 7 };
            assert_eq!(
                run.stdout,
                format!("{expected}\n2\n99\n0\n127\n1\n").as_bytes()
            );
            assert_eq!(run.status.code(), Some(4));
            if let Some(hits) = cache {
                assert_eq!(counters["native.functions_reused"], hits, "{profile}");
                assert_eq!(counters["native.functions_compiled"], 4 - hits);
                let bytes: u64 = fs::read_dir(dir.join("cache/native-v1"))
                    .unwrap()
                    .map(|entry| entry.unwrap().metadata().unwrap().len())
                    .sum();
                assert!(bytes <= budget.get());
                assert_eq!(counters["native.cache_retained_bytes"], bytes);
            }
            assert!(counters["proof.solver_queries"].as_u64().unwrap() > 0);
            (
                result.status,
                result.stderr,
                report["source_proof"]["diagnostics"].clone(),
                Some(fs::read(binary).unwrap()),
            )
        } else {
            assert!(!out.exists());
            assert!(counters.get("native.functions_reused").is_none());
            assert!(counters.get("native.functions_compiled").is_none());
            (
                result.status,
                result.stderr,
                report["diagnostics"].clone(),
                None,
            )
        }
    };
    let foreign = [
        dir.join("cache/.gilt-part-other"),
        dir.join("cache").join("a".repeat(64)),
    ];
    for path in &foreign {
        fs::write(path, "keep").unwrap();
    }
    let cold = build(reviewed, "cold", Some(0));
    assert!(cold.0.success());
    assert_eq!(cold, build(reviewed, "reviewed-clean", None));
    assert_eq!(cold, build(reviewed, "unchanged", Some(4)));
    let edited = reviewed.replace("{ 1 }", "{ identity(7) }");
    let warm = build(&edited, "edited", Some(3));
    assert!(warm.0.success(), "{warm:?}");
    assert_eq!(warm, build(&edited, "clean", None));
    let bad = edited.replace("identity(7)", "identity(0)");
    let failed = build(&bad, "failed", Some(0));
    assert!(!failed.0.success());
    assert_eq!(failed.2[0]["code"], "precondition");
    assert_eq!(failed, build(&bad, "failed-clean", None));
    assert_eq!(cold, build(reviewed, "restored", Some(4)));
    budget.set(0);
    assert_eq!(cold, build(reviewed, "pruned", Some(0)));
    for path in foreign {
        assert_eq!(fs::read(path).unwrap(), b"keep");
    }
    budget.set(1_000_000);
    assert_eq!(cold, build(reviewed, "refilled", Some(0)));
    let cache = dir.join("cache/native-v1");
    let size: u64 = fs::read_dir(&cache)
        .unwrap()
        .map(|entry| entry.unwrap().metadata().unwrap().len())
        .sum();
    budget.set(size - 1);
    assert_eq!(cold, build(reviewed, "partial", Some(3)));
    budget.set(1_000_000);
    assert_eq!(cold, build(reviewed, "after-partial", Some(3)));
    let mut entries = fs::read_dir(&cache).unwrap().map(|e| e.unwrap().path());
    let missing = entries.next().unwrap();
    let staged = cache.join(".gilt-part-ab1234");
    fs::rename(missing, &staged).unwrap();
    fs::File::options()
        .write(true)
        .open(&staged)
        .unwrap()
        .set_len(70)
        .unwrap();
    fs::write(entries.next().unwrap(), b"broken").unwrap();
    let malformed = entries.next().unwrap();
    let key = malformed.file_name().unwrap().to_str().unwrap();
    let payload = r#"{"image":[195],"branch":[],"labels":[[18446744073709551615,0]]}"#;
    let digest = gilt::baseline::hash(format!("{key}{payload}"));
    fs::write(malformed, format!("{digest}{payload}")).unwrap();
    assert_eq!(failed, build(&bad, "failed-damaged", Some(0)));
    assert!(staged.exists());
    assert_eq!(cold, build(reviewed, "recovered", Some(1)));
    assert!(!staged.exists());
    assert_eq!(cold, build(reviewed, "repaired", Some(4)));
    fs::copy(compiler.get(), &other).unwrap();
    fs::OpenOptions::new()
        .append(true)
        .open(&other)
        .unwrap()
        .write_all(b"changed")
        .unwrap();
    compiler.set(&other);
    assert_eq!(cold, build(reviewed, "other-compiler", Some(0)));
    assert_eq!(cold, build(reviewed, "other-warm", Some(4)));

    let profiles = dir.join("required-profiles");
    fs::create_dir(&profiles).unwrap();
    let out = dir.join("required");
    let result = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .env("GILT_NATIVE_CACHE", dir.join("cache"))
        .env("GILT_NATIVE_CACHE_BYTES", budget.get().to_string())
        .env("GILT_PROFILE", &profiles)
        .arg("build")
        .arg(&source)
        .arg("--baseline")
        .arg(&baseline)
        .args([
            "--backend",
            "direct",
            "--require-translation-validation",
            "--out",
        ])
        .arg(&out)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1), "{result:?}");
    assert!(!out.exists());
    let profile = fs::read_dir(profiles).unwrap().next().unwrap().unwrap();
    let profile: Value = serde_json::from_slice(&fs::read(profile.path()).unwrap()).unwrap();
    let counters = &profile["measurements"]["counters"];
    assert_eq!(counters["native.functions_reused"], 4);
    assert_eq!(counters["native.functions_compiled"], 0);
    assert!(counters["proof.solver_queries"].as_u64().unwrap() > 0);
    let report: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["source_proof"]["status"], "passed");
    assert_eq!(report["executables_validated"], false);
    let artifact = &report["artifacts"][0];
    assert_eq!(artifact["translation_validation"], "unsupported");
    assert_eq!(artifact["path"], "program");
    assert_eq!(artifact["sha256"], gilt::baseline::hash(cold.3.unwrap()));
}
#[test]
#[ignore = "requires Z3"]
fn private_proof_cache_reuses_only_verified_obligations() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let cache = dir.join("private");
    fs::create_dir(&cache).unwrap();
    fs::set_permissions(&cache, fs::Permissions::from_mode(0o700)).unwrap();
    let reviewed = "fn one(x:u8)->u8 ensures result == 1; { 1 }
                    fn two(x:u8)->u8 ensures result == 2; { 2 }";
    let baseline = gilt::baseline::snapshot(&gilt::syntax::parse(reviewed).unwrap());
    fs::write(
        dir.join("contracts"),
        serde_json::to_vec(&baseline).unwrap(),
    )
    .unwrap();
    let budget = Cell::new("1024");
    let solver = Cell::new(false);
    let run = |source: &str, name: &str, success: bool| {
        fs::write(dir.join("source.gilt"), source).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_gilt"));
        if solver.get() {
            command.env("GILT_Z3", dir.join("solver"));
        }
        let output = command
            .current_dir(dir)
            .env("GILT_PROOF_CACHE", &cache)
            .env("GILT_PROOF_CACHE_BYTES", budget.get())
            .args([
                "build",
                "source.gilt",
                "--baseline",
                "contracts",
                "--backend",
                "direct",
                "--out",
                name,
            ])
            .output()
            .unwrap();
        assert_eq!(output.status.success(), success, "{output:?}");
        assert_eq!(dir.join(name).exists(), success);
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        if success {
            report["source_proof"].clone()
        } else {
            report
        }
    };
    assert_eq!(run(reviewed, "cold", true)["solver_queries"], 4);
    assert_eq!(run(reviewed, "warm", true)["solver_queries"], 0);
    assert_eq!(
        run(&reviewed.replace("{ 1 }", "{ 1 + 0 }"), "edited", true)["solver_queries"],
        2
    );
    assert!(
        run(&reviewed.replace("{ 1 }", "{ 3 }"), "bad", false)["solver_queries"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert_eq!(
        run(&reviewed.replace("== 1", "== 3"), "changed", false)["diagnostics"][0]["code"],
        "contract-changed"
    );
    for entry in fs::read_dir(cache.join("proof-v1")).unwrap() {
        fs::write(entry.unwrap().path(), b"corrupt").unwrap();
    }
    assert_eq!(run(reviewed, "repaired", true)["solver_queries"], 4);
    let tool = dir.join("solver");
    fs::write(&tool,"#!/bin/sh\nif [ \"$1\" = -version ]; then echo 'Z3 version test'; else cat >/dev/null; printf 'sat\\nunknown\\n'; fi\n").unwrap();
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o700)).unwrap();
    solver.set(true);
    for name in ["unknown", "retry"] {
        assert_eq!(run(reviewed, name, false)["cache_hits"], 0);
    }
    solver.set(false);
    budget.set("invalid");
    assert_eq!(run(reviewed, "invalid-limit", true)["solver_queries"], 4);
    assert_eq!(fs::read_dir(cache.join("proof-v1")).unwrap().count(), 0);
    budget.set("64");
    assert_eq!(run(reviewed, "bounded", true)["solver_queries"], 4);
    assert_eq!(run(reviewed, "bounded-warm", true)["solver_queries"], 2);
    fs::set_permissions(&cache, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(run(reviewed, "public", true)["solver_queries"], 4);
}
