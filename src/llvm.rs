use crate::syntax::{Expr, Function, Kind, Program, Type};
use std::fmt::Write;

fn limit(ty: Type) -> Result<u64, String> {
    match ty {
        Type::Bool => Ok(1),
        Type::U8 => Ok(255),
        Type::U64 => Ok(u64::MAX),
        _ => Err(format!("llvm: unsupported type `{ty}`")),
    }
}

struct Emitter<'a> {
    program: &'a Program,
    function: &'a Function,
    ir: &'a mut String,
}

impl Emitter<'_> {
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
        let unsupported = || format!("llvm: unsupported expression `{expr}`");
        let max = limit(expr.ty.ok_or_else(unsupported)?)?;
        match &expr.kind {
            Kind::Number(n) => Ok(n.to_string()),
            Kind::Bool(b) => Ok(u8::from(*b).to_string()),
            Kind::Name(name) => {
                let i = self
                    .function
                    .params
                    .iter()
                    .position(|(n, _)| n == name)
                    .ok_or_else(unsupported)?;
                Ok(format!("%arg{i}"))
            }
            Kind::Call(name, args) => {
                let index = self
                    .program
                    .functions
                    .iter()
                    .position(|f| f.name == *name)
                    .ok_or_else(unsupported)?;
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
            Kind::If(test, yes, no) => self.branch(test, Some(yes), Some(no)),
            Kind::Not(arg) => {
                let value = self.value(arg)?;
                let id = self.ir.len();
                writeln!(self.ir, "  %v{id} = xor i64 {value}, 1").unwrap();
                Ok(format!("%v{id}"))
            }
            Kind::Binary(op, left, right) => {
                match op.as_str() {
                    "&&" => return self.branch(left, Some(right), None),
                    "||" => return self.branch(left, None, Some(right)),
                    _ => {}
                }
                let a = self.value(left)?;
                let b = self.value(right)?;
                let id = self.ir.len();
                let ir = &mut self.ir;
                let predicate = match op.as_str() {
                    "==" => "eq",
                    "!=" => "ne",
                    "<" => "ult",
                    "<=" => "ule",
                    ">" => "ugt",
                    ">=" => "uge",
                    "+" | "-" | "*" => {
                        let instruction = match op.as_str() {
                            "+" => "add",
                            "-" => "sub",
                            _ => "mul",
                        };
                        writeln!(
                            ir,
                            "  %a{id} = zext i64 {a} to i128
  %b{id} = zext i64 {b} to i128
  %wide{id} = {instruction} i128 %a{id}, %b{id}
  %overflow{id} = icmp ugt i128 %wide{id}, {max}
  br i1 %overflow{id}, label %trap, label %next{id}
next{id}:
  %v{id} = trunc i128 %wide{id} to i64"
                        )
                        .unwrap();
                        return Ok(format!("%v{id}"));
                    }
                    "/" | "%" => {
                        let instruction = if op == "/" { "udiv" } else { "urem" };
                        writeln!(
                            ir,
                            "  %zero{id} = icmp eq i64 {b}, 0
  br i1 %zero{id}, label %trap, label %divide{id}
divide{id}:
  %v{id} = {instruction} i64 {a}, {b}"
                        )
                        .unwrap();
                        return Ok(format!("%v{id}"));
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
    let mut ir = String::from(include_str!("build/runner.ll"));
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
        if !function.requires.is_empty() || function.decreases.is_some() {
            return Err(format!(
                "llvm: unsupported requires or decreases in `{}`",
                function.name
            ));
        }
        limit(function.returns)?;
        writeln!(main, "    i128 {index}, label %run{index}").unwrap();
        writeln!(cases, "run{index}:").unwrap();
        let mut params = Vec::new();
        let mut args = Vec::new();
        for (i, (_, ty)) in function.params.iter().enumerate() {
            let max = limit(*ty)?;
            params.push(format!("i64 %arg{i}"));
            args.push(format!("i64 %x{index}_{i}"));
            writeln!(cases, "  %x{index}_{i} = call i64 @argument(i128 {max})").unwrap();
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
  %written{index} = call i32 (ptr, ...) @printf(ptr @format, i64 %result{index})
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
