use super::{dll, dylib, evidence, object};
use gilt::{profile, syntax::Program};
use std::{fs, path::Path, process::Command};

pub(super) const TOOLS: [(&str, [&str; 2]); 2] = [
    ("windows-x86_64", dll::TOOLS),
    ("macos-arm64", dylib::TOOLS),
];

pub(super) struct Stage<'a> {
    dir: &'a Path,
    prefix: String,
    target: &'static str,
    pub tmp: tempfile::TempDir,
}

impl<'a> Stage<'a> {
    pub fn new(
        program: &Program,
        dir: &'a Path,
        multiple: bool,
        target: &'static str,
        triple: &str,
        export: &str,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let prefix = if multiple {
            format!("{target}/")
        } else {
            String::new()
        };
        let output = dir.join(&prefix);
        if multiple {
            fs::create_dir(&output)?;
        }
        let tmp = compile(program, &output, target, triple, export)?;
        Ok(Self {
            dir,
            prefix,
            target,
            tmp,
        })
    }

    pub fn publish(self, abi: &str, binaries: &[&str]) -> std::io::Result<Vec<serde_json::Value>> {
        let mut artifacts = Vec::new();
        for &name in binaries {
            let path = format!("{}{name}", self.prefix);
            fs::rename(self.tmp.path().join(name), self.dir.join(&path))?;
            profile::count(
                "native.binary_bytes",
                fs::metadata(self.dir.join(&path))?.len() as usize,
            );
            artifacts.push(evidence::artifact(
                self.dir,
                &path,
                self.target,
                "llvm",
                abi,
            )?);
        }
        artifacts.push(evidence::artifact(
            self.dir,
            &format!("{}program.h", self.prefix),
            self.target,
            "llvm",
            abi,
        )?);
        Ok(artifacts)
    }
}

pub(super) fn run(dir: &Path, target: &str, tool: &str, args: &[&str]) -> Result<(), String> {
    let result = Command::new(tool)
        .current_dir(dir)
        .args(args)
        .output()
        .map_err(|e| format!("{target} sharedlib: cannot run {tool}: {e}"))?;
    if !result.status.success() {
        return Err(format!(
            "{target} sharedlib: {tool} failed: {}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        ));
    }
    Ok(())
}

fn compile(
    program: &Program,
    output: &Path,
    target: &str,
    triple: &str,
    export: &str,
) -> Result<tempfile::TempDir, Box<dyn std::error::Error>> {
    let [function] = program.functions.as_slice() else {
        return Err(format!("{target} sharedlib requires exactly one function").into());
    };
    let mut header = String::from("uint32_t gilt_abi_version(void);\n");
    let entry = object::checked_entry(program, function, &mut header)
        .map_err(|e| format!("{target} sharedlib: {e}"))?;
    object::write_header(output, header)?;
    let table = entry.statuses.map(|n| format!("i8 {n}")).join(", ");
    let result = entry
        .constant
        .map_or_else(|| "%input".to_owned(), |n| n.to_string());
    let invalid = object::INVALID_ARGUMENT;
    let symbol = entry.symbol;
    let ir = format!(
        r#"target triple = "{triple}"
@statuses = private constant [256 x i8] [{table}]

define {export}i32 @gilt_abi_version() {{
  ret i32 1
}}

define {export}i32 @{symbol}(i8 zeroext %input, ptr %output) {{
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
    );
    profile::count("native.llvm_bytes", ir.len());
    let tmp = tempfile::tempdir_in(output)?;
    fs::write(tmp.path().join("program.ll"), ir)?;
    run(
        tmp.path(),
        target,
        "clang",
        &[
            &format!("--target={triple}"),
            "-O2",
            "-c",
            "program.ll",
            "-o",
            "program.obj",
        ],
    )?;
    Ok(tmp)
}
