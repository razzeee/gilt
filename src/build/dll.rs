use super::{evidence, object};
use gilt::{profile, syntax::Program};
use std::{fs, path::Path, process::Command};

pub(super) const TOOLS: [&str; 2] = ["clang", "lld-link"];

pub(super) fn build(
    program: &Program,
    dir: &Path,
    multiple: bool,
) -> Result<[serde_json::Value; 3], Box<dyn std::error::Error>> {
    let target = "windows-x86_64";
    let [function] = program.functions.as_slice() else {
        return Err("windows-x86_64 sharedlib requires exactly one function".into());
    };
    let mut header = String::from("uint32_t gilt_abi_version(void);\n");
    let entry = object::checked_entry(program, function, &mut header)
        .map_err(|e| format!("{target} sharedlib: {e}"))?;
    let prefix = if multiple { "windows-x86_64/" } else { "" };
    let output = dir.join(prefix);
    if multiple {
        fs::create_dir(&output)?;
    }
    object::write_header(&output, header)?;
    let ir = emit(entry);
    profile::count("native.llvm_bytes", ir.len());
    let tmp = tempfile::tempdir_in(&output)?;
    fs::write(tmp.path().join("program.ll"), ir)?;
    let compile = [
        "--target=x86_64-pc-windows-msvc",
        "-O2",
        "-c",
        "program.ll",
        "-o",
        "program.obj",
    ];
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
    for (tool, args) in TOOLS.into_iter().zip([compile.as_slice(), link.as_slice()]) {
        let result = Command::new(tool)
            .current_dir(tmp.path())
            .args(args)
            .output()
            .map_err(|e| format!("{target} sharedlib: cannot run {tool}: {e}"))?;
        if !result.status.success() {
            return Err(format!(
                "{target} sharedlib: {tool} failed: {}",
                String::from_utf8_lossy(&result.stderr)
            )
            .into());
        }
    }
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

fn emit(entry: object::CheckedEntry) -> String {
    let table = entry.statuses.map(|n| format!("i8 {n}")).join(", ");
    let result = entry
        .constant
        .map_or_else(|| "%input".to_owned(), |n| n.to_string());
    let invalid = object::INVALID_ARGUMENT;
    let symbol = entry.symbol;
    format!(
        r#"target triple = "x86_64-pc-windows-msvc"
@statuses = private constant [256 x i8] [{table}]

define dllexport i32 @gilt_abi_version() {{
  ret i32 1
}}

define dllexport i32 @{symbol}(i8 %input, ptr %output) {{
  %null = icmp eq ptr %output, null
  br i1 %null, label %invalid, label %check
invalid:
  ret i32 {invalid}
check:
  %index = zext i8 %input to i64
  %slot = getelementptr [256 x i8], ptr @statuses, i64 0, i64 %index
  %status = load i8, ptr %slot
  %ok = icmp eq i8 %status, 0
  br i1 %ok, label %store, label %error
error:
  %code = zext i8 %status to i32
  ret i32 %code
store:
  store i8 {result}, ptr %output
  ret i32 0
}}
"#
    )
}
