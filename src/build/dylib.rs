use super::{evidence, sharedlib};
use gilt::{profile, syntax::Program};
use std::{fs, path::Path};

pub(super) const TOOLS: [&str; 2] = ["clang", "ld64.lld"];

pub(super) fn build(
    program: &Program,
    dir: &Path,
    multiple: bool,
) -> Result<[serde_json::Value; 2], Box<dyn std::error::Error>> {
    let target = "macos-arm64";
    let prefix = if multiple { "macos-arm64/" } else { "" };
    let output = dir.join(prefix);
    if multiple {
        fs::create_dir(&output)?;
    }
    let tmp = sharedlib::compile(program, &output, target, "arm64-apple-macos11", "")?;
    fs::write(
        tmp.path().join("libSystem.tbd"),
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
    sharedlib::run(tmp.path(), target, TOOLS[1], &link)?;
    let path = output.join("libprogram.dylib");
    fs::rename(tmp.path().join("libprogram.dylib"), &path)?;
    profile::count("native.binary_bytes", fs::metadata(path)?.len() as usize);
    let artifact = |name| {
        evidence::artifact(
            dir,
            &format!("{prefix}{name}"),
            target,
            "llvm",
            "aarch64-apple-darwin-gilt-v1",
        )
    };
    Ok([artifact("libprogram.dylib")?, artifact("program.h")?])
}
