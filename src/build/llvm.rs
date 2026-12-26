use gilt::{
    ir::{Arithmetic, ByteExpr, ByteFunction, ByteOp},
    profile,
    syntax::Program,
};
use std::{fmt::Write, fs, path::Path, process::Command};

fn expression(expr: &ByteExpr, ir: &mut String) -> String {
    let (op, left, right) = match &expr.op {
        ByteOp::Argument => return "%x".into(),
        ByteOp::Constant(n) => return n.to_string(),
        ByteOp::Checked(op, left, right) => (op, left, right),
    };
    let a = expression(left, ir);
    let b = expression(right, ir);
    let id = ir.len();
    let instruction = match op {
        Arithmetic::Add => "add",
        Arithmetic::Subtract => "sub",
        Arithmetic::Multiply => "mul",
        Arithmetic::Divide | Arithmetic::Remainder => {
            writeln!(
                ir,
                "  %zero{id} = icmp eq i32 {b}, 0
  br i1 %zero{id}, label %trap, label %divide{id}
divide{id}:"
            )
            .unwrap();
            if matches!(op, Arithmetic::Divide) {
                "udiv"
            } else {
                "urem"
            }
        }
    };
    writeln!(
        ir,
        "  %v{id} = {instruction} i32 {a}, {b}
  %overflow{id} = icmp ugt i32 %v{id}, 255
  br i1 %overflow{id}, label %trap, label %next{id}
next{id}:"
    )
    .unwrap();
    format!("%v{id}")
}

pub(super) fn build(
    program: &Program,
    dir: &Path,
) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let [function] = program.functions.as_slice() else {
        return Err("llvm requires exactly one function".into());
    };
    let function = ByteFunction::lower(function)
        .filter(|_| function.requires.is_empty())
        .ok_or("llvm requires a u8 -> u8 arithmetic function without requires")?;
    let mut ir = String::from(include_str!("runner.ll"));
    writeln!(ir, "\ndefine internal i32 @evaluate(i32 %x) {{").unwrap();
    let result = expression(&function.body, &mut ir);
    writeln!(
        ir,
        "  ret i32 {result}\ntrap:\n  call void @exit(i32 3)\n  unreachable\n}}"
    )
    .unwrap();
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
