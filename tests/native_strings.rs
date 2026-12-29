#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::{fs, process::Command};

#[test]
#[ignore = "requires GCC and Z3"]
fn owned_utf8_survives_input_release_and_failed_requests() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let run = |tool: &str, args: &str| {
        let output = Command::new(tool)
            .current_dir(dir)
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert!(output.status.success(), "{tool} {args}: {output:?}");
        if tool == "./caller" || tool == "./tracked" {
            let report = output.stdout.strip_prefix("x\0😀".as_bytes()).unwrap();
            if tool == "./tracked" {
                print!("{}", String::from_utf8_lossy(report));
            } else {
                assert!(report.is_empty());
            }
        }
    };
    fs::write(
        dir.join("reviewed.gilt"),
        r#"fn clip(s: string, start: u64, n: u64) -> string
            requires start + n <= s.scalar_count;
            ensures result.scalar_count == n;
        { s.slice(0, n) }
        fn prefix(s: string, n: u64) -> string
            requires s.utf8_bytes <= 1048576 && n <= s.scalar_count;
            ensures result.scalar_count == n;
        { s.slice(0, n) }
        fn join(s: string) -> string
            requires s.utf8_bytes <= 1048576;
            ensures result.utf8_bytes == s.utf8_bytes + 2;
        { "ab" + s }"#,
    )
    .unwrap();
    fs::write(
        dir.join("label.gilt"),
        r#"fn clip(s: string, start: u64, n: u64) -> string
            requires start + n <= s.scalar_count;
            ensures result.scalar_count == n;
        { s.slice(start, n) }
        fn prefix(s: string, n: u64) -> string
            requires s.utf8_bytes <= 1048576 && n <= s.scalar_count;
            ensures result.scalar_count == n;
        { ("x" + s).slice(0, n) }
        fn join(s: string) -> string
            requires s.utf8_bytes <= 1048576;
            ensures result.utf8_bytes == s.utf8_bytes + 2;
        { s + "é" }"#,
    )
    .unwrap();
    let gilt = env!("CARGO_BIN_EXE_gilt");
    run(gilt, "baseline reviewed.gilt --out trusted.json");
    run(
        gilt,
        "build label.gilt --baseline trusted.json --backend c --emit sharedlib --out lib",
    );
    fs::write(dir.join("caller.c"), include_str!("native_strings.c")).unwrap();
    run(
        "gcc",
        "-std=c11 -Wall -Werror -Ilib caller.c -Llib -lprogram -Wl,-rpath,$ORIGIN/lib -o caller",
    );
    run("./caller", "");
    run(
        "gcc",
        "-std=c11 -O1 -DTRACK_ALLOCATIONS -Ilib caller.c lib/program.c -Wl,--wrap=malloc,--wrap=free -o tracked",
    );
    run("./tracked", "");
}
