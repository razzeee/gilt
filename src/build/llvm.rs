use super::{object, sharedlib};
use gilt::{
    profile,
    syntax::{Function, Kind, Program},
};
use std::{fmt::Write, fs, path::Path, process::Command};

fn tagged_function(f: &Function, ir: &mut String, header: &mut String) -> Result<(), String> {
    let unsupported = || {
        format!(
            "llvm sharedlib: expected a tagged identity or a match returning constructors with bound or literal payloads, without requires or decreases, in {} at bytes {}..{}",
            f.name, f.span.start, f.span.end
        )
    };
    let [(argument, input)] = f.params.as_slice() else {
        return Err(unsupported());
    };
    let cases = input.cases().ok_or_else(unsupported)?;
    if f.returns.cases().is_none()
        || !f.requires.is_empty()
        || f.decreases.is_some()
        || !f
            .name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(unsupported());
    }
    let symbol = format!("gilt_v1_{}", f.name);
    writeln!(
        header,
        "int32_t {symbol}(gilt_tagged_v1 input, gilt_tagged_v1 *output);"
    )
    .unwrap();
    writeln!(
        ir,
        "define i32 @{symbol}(i64 %tag, i64 %payload, ptr %output) {{
  %null = icmp eq ptr %output, null
  br i1 %null, label %invalid, label %select
invalid:
  ret i32 {}
select:
  switch i64 %tag, label %invalid [i64 0, label %case0 i64 1, label %case1]",
        object::INVALID_ARGUMENT
    )
    .unwrap();
    for (case, ty) in cases {
        let i = case.tag();
        let object::PayloadRange { bias, limit } = object::payload_range(ty);
        writeln!(
            ir,
            "case{i}:
  %biased{i} = add i64 %payload, {bias}
  %valid{i} = icmp ule i64 %biased{i}, {limit}
  br i1 %valid{i}, label %store{i}, label %invalid
store{i}:"
        )
        .unwrap();
        let mut payload_value = || {
            let width = limit.count_ones();
            if width == 64 || width == 0 {
                return "%payload".to_string();
            }
            let extend = if bias == 0 { "zext" } else { "sext" };
            writeln!(
                ir,
                "  %narrow{i} = trunc i64 %payload to i{width}
  %value{i} = {extend} i{width} %narrow{i} to i64"
            )
            .unwrap();
            format!("%value{i}")
        };
        let (tag, value) = match &f.body.kind {
            Kind::Name(name) if name == argument => (i, payload_value()),
            Kind::Match(expr, arms) if matches!(&expr.kind, Kind::Name(n) if n == argument) => {
                let arm = arms
                    .iter()
                    .find(|arm| arm.name == case.name())
                    .ok_or_else(unsupported)?;
                let Kind::Construct(result, payload) = &arm.body.kind else {
                    return Err(unsupported());
                };
                let value = match payload.as_ref().map(|p| &p.kind) {
                    None => "0".into(),
                    Some(Kind::Name(n)) if arm.binding.as_ref() == Some(n) => payload_value(),
                    Some(Kind::Bool(b)) => u8::from(*b).to_string(),
                    Some(Kind::Number(n)) => n.to_string(),
                    Some(Kind::Neg(n)) if matches!(n.kind, Kind::Number(_)) => format!("-{n}"),
                    _ => return Err(unsupported()),
                };
                (result.tag(), value)
            }
            _ => return Err(unsupported()),
        };
        writeln!(
            ir,
            "  store i64 {tag}, ptr %output
  %slot{i} = getelementptr i64, ptr %output, i64 1
  store i64 {value}, ptr %slot{i}
  ret i32 0"
        )
        .unwrap();
    }
    ir.push_str("}\n");
    Ok(())
}

pub(super) fn sharedlib(
    program: &Program,
    dir: &Path,
) -> Result<[serde_json::Value; 2], Box<dyn std::error::Error>> {
    if program.functions.is_empty() {
        return Err("llvm sharedlib requires at least one function".into());
    }
    let mut header = format!(
        "uint32_t gilt_abi_version(void);\n{}",
        object::TAGGED_HEADER
    );
    let mut ir = String::from("define i32 @gilt_abi_version() { ret i32 1 }\n");
    for f in &program.functions {
        tagged_function(f, &mut ir, &mut header)?;
    }
    object::write_header(dir, header)?;
    profile::count("native.llvm_bytes", ir.len());
    fs::write(dir.join("program.ll"), ir)?;
    sharedlib::run(
        dir,
        "native",
        "clang",
        &[
            "-O2",
            "-shared",
            "-fPIC",
            "program.ll",
            "-o",
            "libprogram.so",
        ],
    )?;
    profile::count(
        "native.binary_bytes",
        fs::metadata(dir.join("libprogram.so"))?.len() as usize,
    );
    let artifact =
        |path| super::evidence::artifact(dir, path, "native", "llvm", "x86_64-linux-sysv-gilt-v1");
    Ok([artifact("libprogram.so")?, artifact("program.h")?])
}

pub(super) fn build(
    program: &Program,
    dir: &Path,
) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let ir = gilt::llvm::emit(program)?;
    profile::count("native.llvm_bytes", ir.len());
    fs::write(dir.join("program.ll"), ir)?;
    let output = Command::new("clang")
        .arg("-O2")
        .arg(dir.join("program.ll"))
        .arg("-o")
        .arg(dir.join("program"))
        .output()
        .map_err(|e| format!("native llvm: cannot run clang: {e}"))?;
    fs::write(dir.join("compiler.log"), &output.stderr)?;
    if !output.status.success() {
        return Err(format!(
            "native llvm: clang failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    let target = Command::new("clang").arg("-dumpmachine").output()?;
    let abi = String::from_utf8(target.stdout)?;
    if !target.status.success() || abi.trim().is_empty() {
        return Err("cannot determine Clang target ABI".into());
    }
    profile::count(
        "native.binary_bytes",
        fs::metadata(dir.join("program"))?.len() as usize,
    );
    Ok(super::evidence::artifact(
        dir,
        "program",
        "native",
        "llvm",
        abi.trim(),
    )?)
}
