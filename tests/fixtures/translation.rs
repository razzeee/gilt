use serde_json::json;
use std::{fs, path::Path, process::Command};

pub fn reviewed(path: &Path, names: &[&str]) {
    let contracts = json!({
        "small":{"parameters":[["x","u8"]],"returns":"bool","requires":[],"ensures":["(result == (x < 42))"]},
        "ratio":{"parameters":[["x","u64"],["d","u64"]],"returns":"u64","requires":["(d != 0)"],"ensures":["true"]},
        "half":{"parameters":[["x","u64"]],"returns":"u64","requires":[],"ensures":["(result > 0)"]},
        "next":{"parameters":[["x","u8"]],"returns":"u8","requires":[],"ensures":["(result > 0)"]},
        "fixed":{"parameters":[["x","u8"]],"returns":"u8","requires":[],"ensures":["(result == 213)"]},
        "echo":{"parameters":[["x","u8"]],"returns":"u8","requires":[],"ensures":["(result == x)"]},
        "id":{"parameters":[["x","u64"]],"returns":"u64","requires":[],"ensures":["(result == x)"]},
        "covers":{"parameters":[["balance","u64"],["amount","u64"]],"returns":"bool","requires":[],"ensures":["true"]},
        "transfer":{"parameters":[["balance","u64"],["amount","u64"],["limit","u64"]],"returns":"bool","requires":[],"ensures":["true"]},
        "below":{"parameters":[["balance","u64"],["amount","u64"]],"returns":"bool","requires":[],"ensures":["true"]},
        "allowed":{"parameters":[["x","u64"],["limit","u64"]],"returns":"bool","requires":[],"ensures":["true"]},
        "left":{"parameters":[["x","u64"],["y","u64"]],"returns":"u64","requires":[],"ensures":["true"]}
    });
    let mut baseline =
        json!({"schema_version":1,"semantics":"proof-pure-unsigned-v2","functions":{}});
    for &name in names {
        baseline["functions"][name] = contracts[name].clone();
    }
    fs::write(path, baseline.to_string()).unwrap();
}

pub fn gilt(dir: &Path, args: &[&str], success: bool) -> Vec<u8> {
    let output = Command::new(env!("CARGO_BIN_EXE_gilt"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(output.status.success(), success, "{output:?}");
    output.stdout
}
