fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=VERSION");
    let file = std::fs::read_to_string("VERSION").expect("cannot read VERSION");
    let version = file.strip_suffix('\n').unwrap_or(&file);
    assert_eq!(
        version,
        env!("CARGO_PKG_VERSION"),
        "Cargo.toml must match VERSION"
    );
    let prerelease = env!("CARGO_PKG_VERSION_PRE");
    assert!(
        env!("CARGO_PKG_VERSION_MAJOR").len() == 4
            && matches!(env!("CARGO_PKG_VERSION_MINOR").parse::<u8>(), Ok(1..=12))
            && !version.contains('+')
            && (prerelease.is_empty()
                || prerelease.split_once('.').is_some_and(|(label, number)| {
                    !label.is_empty()
                        && label.bytes().all(|b| b.is_ascii_lowercase())
                        && !number.is_empty()
                        && !number.starts_with('0')
                        && number.bytes().all(|b| b.is_ascii_digit())
                })),
        "VERSION: expected YYYY.M.PATCH with optional -label.N starting at 1"
    );
    #[cfg(feature = "editor")]
    {
        let src = "vendor/tree-sitter-gilt";
        println!("cargo:rerun-if-changed={src}");
        cc::Build::new()
            .include(src)
            .file(format!("{src}/parser.c"))
            .compile("gilt_parser");
    }
}
