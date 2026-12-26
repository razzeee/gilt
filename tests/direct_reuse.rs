#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use serde_json::Value;
use std::{cell::Cell, fs, io::Write, process::Command};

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
                let bytes: u64 = fs::read_dir(dir.join("cache"))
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
    budget.set(1);
    assert_eq!(cold, build(reviewed, "pruned", Some(0)));
    budget.set(1_000_000);
    assert_eq!(cold, build(reviewed, "refilled", Some(0)));
    let cache = dir.join("cache");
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
