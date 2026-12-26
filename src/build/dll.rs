use super::{evidence, sharedlib};
use gilt::{profile, syntax::Program};
use std::{fs, path::Path};

pub(super) const TOOLS: [&str; 2] = ["clang", "lld-link"];

pub(super) fn build(
    program: &Program,
    dir: &Path,
    multiple: bool,
) -> Result<[serde_json::Value; 3], Box<dyn std::error::Error>> {
    let target = "windows-x86_64";
    let prefix = if multiple { "windows-x86_64/" } else { "" };
    let output = dir.join(prefix);
    if multiple {
        fs::create_dir(&output)?;
    }
    let tmp = sharedlib::compile(
        program,
        &output,
        target,
        "x86_64-pc-windows-msvc",
        "dllexport ",
    )?;
    let link = [
        "/dll",
        "/noentry",
        "/nodefaultlib",
        "/machine:x64",
        "/timestamp:0",
        "/out:program.dll",
        "/implib:program.lib",
        "program.obj",
    ];
    sharedlib::run(tmp.path(), target, TOOLS[1], &link)?;
    for file in ["program.dll", "program.lib"] {
        fs::rename(tmp.path().join(file), output.join(file))?;
        profile::count(
            "native.binary_bytes",
            fs::metadata(output.join(file))?.len() as usize,
        );
    }
    let artifact = |name| {
        evidence::artifact(
            dir,
            &format!("{prefix}{name}"),
            target,
            "llvm",
            "x86_64-windows-gilt-v1",
        )
    };
    Ok([
        artifact("program.dll")?,
        artifact("program.lib")?,
        artifact("program.h")?,
    ])
}
