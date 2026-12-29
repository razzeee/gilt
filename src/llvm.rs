use crate::{
    ir::{self, Arithmetic, Comparison, Node, Op},
    syntax::{Expr, Function, Kind, Program, Type},
};
use num_bigint::BigInt;
use std::fmt::Write;

fn bounds(ty: Type) -> Result<(BigInt, BigInt), String> {
    if ty == Type::Bool {
        return Ok((0.into(), 1.into()));
    }
    let max = ty
        .maximum()
        .ok_or_else(|| format!("llvm: unsupported type `{ty}`"))?;
    Ok((ty.minimum(), max))
}

fn extension(ty: Type) -> &'static str {
    if ty.is_signed() { "sext" } else { "zext" }
}

struct Emitter<'a> {
    program: &'a Program,
    function: &'a Function,
    ir: &'a mut String,
}

impl Emitter<'_> {
    fn checked(&mut self, ty: Type, id: usize) -> Result<String, String> {
        let (min, max) = bounds(ty)?;
        writeln!(
            self.ir,
            "  %low{id} = icmp slt i128 %wide{id}, {min}
  %high{id} = icmp sgt i128 %wide{id}, {max}
  %overflow{id} = or i1 %low{id}, %high{id}
  br i1 %overflow{id}, label %trap, label %next{id}
next{id}:
  %v{id} = trunc i128 %wide{id} to i64"
        )
        .unwrap();
        Ok(format!("%v{id}"))
    }

    fn branch(
        &mut self,
        condition: &Expr,
        yes: Option<&Expr>,
        no: Option<&Expr>,
    ) -> Result<String, String> {
        let test = self.value(condition)?;
        let id = self.ir.len();
        writeln!(
            self.ir,
            "  %test{id} = icmp ne i64 {test}, 0
  br i1 %test{id}, label %yes{id}, label %no{id}
yes{id}:"
        )
        .unwrap();
        let a = match yes {
            Some(expr) => self.value(expr)?,
            None => "1".into(),
        };
        writeln!(
            self.ir,
            "  br label %then{id}\nthen{id}:\n  br label %join{id}\nno{id}:"
        )
        .unwrap();
        let b = match no {
            Some(expr) => self.value(expr)?,
            None => "0".into(),
        };
        writeln!(
            self.ir,
            "  br label %else{id}
else{id}:
  br label %join{id}
join{id}:
  %v{id} = phi i64 [{a}, %then{id}], [{b}, %else{id}]"
        )
        .unwrap();
        Ok(format!("%v{id}"))
    }

    fn value(&mut self, expr: &Expr) -> Result<String, String> {
        let unsupported = || {
            format!(
                "llvm: unsupported expression `{expr}` at bytes {}..{}",
                expr.start, expr.end
            )
        };
        let ty = expr.ty.ok_or_else(unsupported)?;
        bounds(ty)?;
        match &expr.kind {
            Kind::Number(n) => return Ok(n.to_string()),
            Kind::Neg(arg) | Kind::Convert(_, _, arg) => {
                let value = self.value(arg)?;
                let id = self.ir.len();
                let extend = extension(arg.ty.ok_or_else(unsupported)?);
                if matches!(expr.kind, Kind::Neg(_)) {
                    writeln!(self.ir, "  %arg{id}_wide = {extend} i64 {value} to i128\n  %wide{id} = sub i128 0, %arg{id}_wide").unwrap();
                } else {
                    writeln!(self.ir, "  %wide{id} = {extend} i64 {value} to i128").unwrap();
                }
                return self.checked(ty, id);
            }
            _ => {}
        }
        let node = Node::lower(expr).ok_or_else(unsupported)?;
        match node.op {
            Op::Constant(n) => Ok(n.to_string()),
            Op::Load(name) => {
                let i = self
                    .function
                    .params
                    .iter()
                    .position(|(n, _)| n == name)
                    .ok_or_else(unsupported)?;
                Ok(format!("%arg{i}"))
            }
            Op::Call { callee, args } => {
                let index = ir::entry(self.program, callee).ok_or_else(unsupported)?;
                let mut values = Vec::new();
                for arg in args {
                    values.push(format!("i64 {}", self.value(arg)?));
                }
                let id = self.ir.len();
                writeln!(
                    self.ir,
                    "  %v{id} = call i64 @f{index}({})",
                    values.join(", ")
                )
                .unwrap();
                Ok(format!("%v{id}"))
            }
            Op::Select(test, yes, no) => self.branch(test, yes, no),
            Op::Not(arg) => {
                let value = self.value(arg)?;
                let id = self.ir.len();
                writeln!(self.ir, "  %v{id} = xor i64 {value}, 1").unwrap();
                Ok(format!("%v{id}"))
            }
            Op::Checked(_, left, right) | Op::Compare(_, left, right) => {
                let a = self.value(left)?;
                let b = self.value(right)?;
                let operand = left.ty.ok_or_else(unsupported)?;
                let id = self.ir.len();
                let ir = &mut self.ir;
                let predicate = match node.op {
                    Op::Compare(cmp, ..) => match cmp {
                        Comparison::Equal => "eq",
                        Comparison::Unequal => "ne",
                        Comparison::Less if operand.is_signed() => "slt",
                        Comparison::AtMost if operand.is_signed() => "sle",
                        Comparison::Greater if operand.is_signed() => "sgt",
                        Comparison::AtLeast if operand.is_signed() => "sge",
                        Comparison::Less => "ult",
                        Comparison::AtMost => "ule",
                        Comparison::Greater => "ugt",
                        Comparison::AtLeast => "uge",
                    },
                    Op::Checked(op, ..) => {
                        let extend = extension(operand);
                        let instruction = match op {
                            Arithmetic::Add => "add",
                            Arithmetic::Subtract => "sub",
                            Arithmetic::Multiply => "mul",
                            Arithmetic::Divide if operand.is_signed() => "sdiv",
                            Arithmetic::Remainder if operand.is_signed() => "srem",
                            Arithmetic::Divide => "udiv",
                            Arithmetic::Remainder => "urem",
                        };
                        if matches!(op, Arithmetic::Divide | Arithmetic::Remainder) {
                            writeln!(
                                ir,
                                "  %zero{id} = icmp eq i64 {b}, 0
  br i1 %zero{id}, label %trap, label %divide{id}
divide{id}:"
                            )
                            .unwrap();
                        }
                        writeln!(
                            ir,
                            "  %a{id} = {extend} i64 {a} to i128
  %b{id} = {extend} i64 {b} to i128
  %wide{id} = {instruction} i128 %a{id}, %b{id}"
                        )
                        .unwrap();
                        return self.checked(ty, id);
                    }
                    _ => return Err(unsupported()),
                };
                writeln!(
                    ir,
                    "  %cmp{id} = icmp {predicate} i64 {a}, {b}\n  %v{id} = zext i1 %cmp{id} to i64"
                )
                .unwrap();
                Ok(format!("%v{id}"))
            }
            _ => Err(unsupported()),
        }
    }
}

pub fn emit(program: &Program) -> Result<String, String> {
    program
        .reject_floats("LLVM export")
        .map_err(|d| d.message)?;
    let mut ir = String::from(include_str!("build/runner.ll"));
    if program
        .functions
        .iter()
        .any(|f| f.returns.is_signed() || f.params.iter().any(|(_, ty)| ty.is_signed()))
    {
        ir.push_str(include_str!("build/signed_argument.ll"));
    }
    let stdin = if cfg!(windows) {
        ir.push_str("declare ptr @__acrt_iob_func(i32)\n");
        "call ptr @__acrt_iob_func(i32 0)"
    } else if cfg!(target_vendor = "apple") || cfg!(target_os = "freebsd") {
        ir.push_str("@__stdinp = external global ptr\n");
        "load ptr, ptr @__stdinp"
    } else {
        ir.push_str("@stdin = external global ptr\n");
        "load ptr, ptr @stdin"
    };
    let mut main = String::from(
        "define i32 @main() {\n  br label %loop\nloop:\n  %index = call i128 @number()\n  switch i128 %index, label %invalid [i128 -1, label %finish\n",
    );
    let mut cases = String::new();
    for (index, function) in program.functions.iter().enumerate() {
        if let Some(condition) = function.requires.first() {
            return Err(format!(
                "llvm: unsupported requires in `{}` at bytes {}..{}",
                function.name, condition.start, condition.end
            ));
        }
        if function.decreases.is_some() {
            return Err(format!(
                "llvm: unsupported decreases in `{}` at bytes {}..{}",
                function.name, function.decreases_start, function.header_end
            ));
        }
        bounds(function.returns)?;
        let format = if function.returns.is_signed() {
            "signed"
        } else {
            "format"
        };
        writeln!(main, "    i128 {index}, label %run{index}").unwrap();
        writeln!(cases, "run{index}:").unwrap();
        let mut params = Vec::new();
        let mut args = Vec::new();
        for (i, (_, ty)) in function.params.iter().enumerate() {
            let (_, max) = bounds(*ty)?;
            let reader = if ty.is_signed() {
                "signed_argument"
            } else {
                "argument"
            };
            params.push(format!("i64 %arg{i}"));
            args.push(format!("i64 %x{index}_{i}"));
            writeln!(cases, "  %x{index}_{i} = call i64 @{reader}(i128 {max})").unwrap();
        }
        writeln!(
            ir,
            "define internal i64 @f{index}({}) {{",
            params.join(", ")
        )
        .unwrap();
        let result = Emitter {
            program,
            function,
            ir: &mut ir,
        }
        .value(&function.body)?;
        writeln!(
            ir,
            "  ret i64 {result}\ntrap:\n  call void @exit(i32 3)\n  unreachable\n}}"
        )
        .unwrap();
        writeln!(
            cases,
            "  %result{index} = call i64 @f{index}({})
  %written{index} = call i32 (ptr, ...) @printf(ptr @{format}, i64 %result{index})
  %error{index} = icmp slt i32 %written{index}, 0
  br i1 %error{index}, label %failed, label %loop",
            args.join(", ")
        )
        .unwrap();
    }
    writeln!(
        ir,
        "{main}  ]\n{cases}failed:\n  ret i32 1\ninvalid:\n  ret i32 4\nfinish:
  %input = {stdin}
  %read_error = call i32 @ferror(ptr %input)
  %status = call i32 @fflush(ptr null)
  %errors = or i32 %read_error, %status
  %bad = icmp ne i32 %errors, 0
  %exit = zext i1 %bad to i32
  ret i32 %exit\n}}"
    )
    .unwrap();
    Ok(ir)
}
