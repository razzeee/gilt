use std::{fs, process::Command};

#[test]
#[ignore = "requires Z3"]
fn windows_arm64_cross_build_identifies_an_unexecuted_console_pe() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let gilt = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gilt"))
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap()
    };
    let source = "fn echo(x: u64) -> u64 ensures result == x; { x }";
    fs::write(dir.join("echo.gilt"), source).unwrap();
    let baseline = gilt(&["baseline", "echo.gilt", "--out", "trusted.json"]);
    assert!(baseline.status.success(), "{baseline:?}");
    let build = || {
        gilt(&[
            "build",
            "echo.gilt",
            "--baseline",
            "trusted.json",
            "--target",
            "windows-arm64",
            "--backend",
            "direct",
            "--out",
            "win",
        ])
    };
    let output = build();
    assert!(output.status.success(), "{output:?}");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let artifact = &report["artifacts"][0];
    assert_eq!(artifact["target"], "windows-arm64");
    assert_eq!(artifact["abi"], "aarch64-windows");
    assert_eq!(artifact["execution"], "not-run");
    assert_eq!(artifact["translation_validation"], "not-run");
    let bytes = fs::read(dir.join("win/program.exe")).unwrap();
    assert_eq!(artifact["sha256"], gilt::baseline::hash(&bytes));
    assert_eq!(&bytes[..2], b"MZ");
    let pe = u32::from_le_bytes(bytes[60..64].try_into().unwrap()) as usize;
    assert_eq!(&bytes[pe..pe + 6], b"PE\0\0\x64\xaa");
    let header = pe + 24;
    assert_eq!(&bytes[header..header + 2], &[0x0b, 2]);
    assert_eq!(&bytes[header + 68..header + 70], &[3, 0]);
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let text = header + 240;
    let data = text + 40;
    assert_eq!(word(header + 16), word(text + 12));
    let offset = |rva: usize| word(data + 20) + (rva - word(data + 12));
    let imports = offset(word(header + 120));
    let dll = offset(word(imports + 12));
    assert_eq!(&bytes[dll..dll + 11], b"msvcrt.dll\0");
    let lookup = offset(word(imports));
    let iat = offset(word(imports + 16));
    assert_eq!(iat, offset(word(header + 208)));
    assert_eq!(word(header + 212), 32);
    assert_eq!(&bytes[lookup..lookup + 32], &bytes[iat..iat + 32]);
    assert_eq!(&bytes[iat + 24..iat + 32], &[0; 8]);
    for (slot, symbol) in ["getchar\0", "printf\0", "exit\0"].iter().enumerate() {
        let thunk = iat + 8 * slot;
        assert_eq!(word(thunk + 4), 0);
        let name = offset(word(thunk)) + 2;
        assert_eq!(&bytes[name..name + symbol.len()], symbol.as_bytes());
    }

    fs::rename(dir.join("win"), dir.join("valid")).unwrap();
    fs::write(dir.join("echo.gilt"), source.replace("{ x }", "{ x + 0 }")).unwrap();
    let unsupported = build();
    assert!(!unsupported.status.success());
    assert!(String::from_utf8_lossy(&unsupported.stderr).contains("windows-arm64"));
    assert!(!dir.join("win").exists());
}
