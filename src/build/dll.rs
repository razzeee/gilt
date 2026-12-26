use super::sharedlib;
use gilt::syntax::Program;
use std::path::Path;

pub(super) const TOOLS: [&str; 2] = ["clang", "lld-link"];

pub(super) fn build(
    program: &Program,
    dir: &Path,
    multiple: bool,
) -> Result<Vec<serde_json::Value>, Box<dyn std::error::Error>> {
    let target = "windows-x86_64";
    let stage = sharedlib::Stage::new(
        program,
        dir,
        multiple,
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
    sharedlib::run(stage.tmp.path(), target, TOOLS[1], &link)?;
    Ok(stage.publish("x86_64-windows-gilt-v1", &["program.dll", "program.lib"])?)
}
