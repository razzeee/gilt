#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::{fs, process::Command};

#[test]
#[ignore = "requires Z3"]
fn direct_nested_matches_check_only_the_selected_payload_width() {
    let source = "
        fn choose(x: Result<u64, bool>, y: Option<u8>) -> Result<u8, u64> {
            match x {
                Ok(n) => match y { None => Err(n), Some(b) => Ok(b) },
                Err(flag) => if flag { Err(18446744073709551615) } else { Ok(0) }
            }
        }
        fn decode(x: Result<u8, u64>) -> Option<u64> {
            match x { Ok(b) => None, Err(n) => Some(n) }
        }
        fn forward(x: Result<u64, bool>, y: Option<u8>) -> u64 {
            match decode(choose(x, y)) { None => 7, Some(n) => n }
        }";
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(dir.join("policy.gilt"), source).unwrap();
    let reviewed = "
        fn choose(x:Result<u64,bool>,y:Option<u8>)->Result<u8,u64> { Ok(0) }
        fn decode(x:Result<u8,u64>)->Option<u64> { None }
        fn forward(x:Result<u64,bool>,y:Option<u8>)->u64 { 7 }";
    let trusted = gilt::baseline::snapshot(&gilt::syntax::parse(reviewed).unwrap());
    fs::write(
        dir.join("trusted.json"),
        serde_json::to_vec(&trusted).unwrap(),
    )
    .unwrap();
    let cache = dir.join("cache");
    let profiles = dir.join("profiles");
    fs::create_dir(&cache).unwrap();
    fs::create_dir(&profiles).unwrap();
    let built = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir)
        .env("GILT_NATIVE_CACHE", &cache)
        .env("GILT_PROFILE", &profiles)
        .args([
            "build",
            "policy.gilt",
            "--baseline",
            "trusted.json",
            "--backend",
            "direct",
            "--out",
            "app",
        ])
        .output()
        .unwrap();
    assert!(built.status.success(), "{built:?}");
    let report: serde_json::Value = serde_json::from_slice(&built.stdout).unwrap();
    assert_eq!(report["source_proof"]["status"], "passed");
    assert_eq!(report["artifacts"][0]["backend"], "direct");
    assert!(fs::read_dir(cache).unwrap().next().is_none());
    let profile = fs::read_dir(profiles).unwrap().next().unwrap().unwrap();
    let profile: serde_json::Value =
        serde_json::from_slice(&fs::read(profile.path()).unwrap()).unwrap();
    let counters = &profile["measurements"]["counters"];
    assert!(counters["native.binary_bytes"].as_u64().unwrap() > 0);
    assert!(counters.get("native.functions_reused").is_none());
    assert!(counters.get("native.functions_compiled").is_none());
    let run = |input: &str| {
        let path = dir.join("input");
        fs::write(&path, input).unwrap();
        Command::new(dir.join("app/program"))
            .stdin(fs::File::open(path).unwrap())
            .output()
            .unwrap()
    };
    let mut input = String::from(
        "0 0 18446744073709551615 0 0\n0 1 1 0 0\n0 1 0 1 255\n1 0 255\n1 1 18446744073709551615\n2 0 9223372036854775808 0 0\n2 0 1 1 0\n",
    );
    let mut expected = String::from(
        "1 18446744073709551615\n1 18446744073709551615\n0 0\n0 0\n1 18446744073709551615\n9223372036854775808\n7\n",
    );
    for b in 0..=255 {
        input.push_str(&format!("0 0 42 1 {b}\n"));
        expected.push_str(&format!("0 {b}\n"));
    }
    let result = run(&input);
    assert!(result.status.success(), "{result:?}");
    assert_eq!(String::from_utf8(result.stdout).unwrap(), expected);
    for bad in [
        "0 2 0 0 0",
        "0 1 2 0 0",
        "0 0 1 2 0",
        "0 0 1 0 1",
        "0 0 1 1 256",
        "1 0 256",
        "1 1 18446744073709551616",
        "1 4294967296 1",
        "1 1",
    ] {
        let result = run(bad);
        assert_eq!(result.status.code(), Some(4), "{bad}");
        assert!(result.stdout.is_empty(), "{bad}");
    }
}
