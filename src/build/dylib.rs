use super::sharedlib;
use gilt::syntax::Program;
use std::{fs, path::Path};

pub(super) const TOOLS: [&str; 2] = ["clang", "ld64.lld"];

pub(super) fn build(
    program: &Program,
    dir: &Path,
    multiple: bool,
) -> Result<Vec<serde_json::Value>, Box<dyn std::error::Error>> {
    let target = "macos-arm64";
    let stage = sharedlib::Stage::new(program, dir, multiple, target, "arm64-apple-macos11", "")?;
    fs::write(
        stage.tmp.path().join("libSystem.tbd"),
        "--- !tapi-tbd-v3
archs: [ arm64 ]
platform: macosx
install-name: /usr/lib/libSystem.B.dylib
...
",
    )?;
    let link = [
        "-dylib",
        "-arch",
        "arm64",
        "-platform_version",
        "macos",
        "11.0",
        "11.0",
        "-install_name",
        "@rpath/libprogram.dylib",
        "-adhoc_codesign",
        "-needed_library",
        "libSystem.tbd",
        "program.obj",
        "-o",
        "libprogram.dylib",
    ];
    sharedlib::run(stage.tmp.path(), target, TOOLS[1], &link)?;
    Ok(stage.publish("aarch64-apple-darwin-gilt-v1", &["libprogram.dylib"])?)
}
