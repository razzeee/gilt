use crate::{
    ir::{Arithmetic, ByteExpr, ByteOp},
    syntax::{Expr, Kind, Program, Type},
};
use std::fmt::Write;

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

fn emit_return(expr: &Expr, argument: &str, ir: &mut String) -> Result<(), String> {
    let value = |e: &Expr, ir: &mut String| -> Result<String, String> {
        let byte = ByteExpr::lower(e, argument)
            .ok_or_else(|| format!("llvm: unsupported byte expression `{e}`"))?;
        Ok(expression(&byte, ir))
    };
    if let Kind::If(condition, yes, no) = &expr.kind {
        let Kind::Binary(op, left, right) = &condition.kind else {
            return Err(format!("llvm: unsupported condition `{condition}`"));
        };
        let predicate = match op.as_str() {
            "==" => "eq",
            "!=" => "ne",
            "<" => "ult",
            "<=" => "ule",
            ">" => "ugt",
            ">=" => "uge",
            _ => {
                return Err(format!(
                    "llvm: unsupported operator `{op}` in `{condition}`"
                ));
            }
        };
        let a = value(left, ir)?;
        let b = value(right, ir)?;
        let id = ir.len();
        writeln!(
            ir,
            "  %test{id} = icmp {predicate} i32 {a}, {b}
  br i1 %test{id}, label %yes{id}, label %no{id}
yes{id}:"
        )
        .unwrap();
        emit_return(yes, argument, ir)?;
        writeln!(ir, "no{id}:").unwrap();
        emit_return(no, argument, ir)
    } else {
        let result = value(expr, ir)?;
        writeln!(ir, "  ret i32 {result}").unwrap();
        Ok(())
    }
}

pub fn emit(program: &Program) -> Result<String, String> {
    let [function] = program.functions.as_slice() else {
        return Err("llvm requires exactly one function".into());
    };
    let [(argument, Type::U8)] = function.params.as_slice() else {
        return Err("llvm requires one u8 argument".into());
    };
    if function.returns != Type::U8 || !function.requires.is_empty() {
        return Err("llvm requires a u8 result and no requires clauses".into());
    }
    let mut ir = String::from(include_str!("build/runner.ll"));
    writeln!(ir, "\ndefine internal i32 @evaluate(i32 %x) {{").unwrap();
    emit_return(&function.body, argument, &mut ir)?;
    writeln!(ir, "trap:\n  call void @exit(i32 3)\n  unreachable\n}}").unwrap();
    Ok(ir)
}
