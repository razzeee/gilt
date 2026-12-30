//! Exhaustive execution validation of checked C translation over finite domains.
use crate::{
    engine::{self, Value},
    ir::{Arithmetic, ByteExpr, ByteFunction, ByteOp},
    profile,
    syntax::{self, Expr, Kind, Program, Type},
};
use num_traits::ToPrimitive;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};
use wait_timeout::ChildExt;

fn arithmetic(op: Arithmetic, left: String, right: String, max: &str) -> String {
    let index = match op {
        Arithmetic::Add => 0,
        Arithmetic::Subtract => 1,
        Arithmetic::Multiply => 2,
        Arithmetic::Divide => 3,
        Arithmetic::Remainder => 4,
    };
    format!("arith({index},{left},{right},{max})")
}

fn byte_expression(expr: &ByteExpr) -> String {
    match &expr.op {
        ByteOp::Argument => "a0".into(),
        ByteOp::Constant(n) => format!("UINT64_C({n})"),
        ByteOp::Checked(op, left, right) => {
            arithmetic(*op, byte_expression(left), byte_expression(right), "255")
        }
    }
}

fn expression(
    expr: &Expr,
    program: &Program,
    names: &BTreeMap<String, String>,
) -> Result<String, String> {
    Ok(match &expr.kind {
        Kind::Field(input, field) if input.ty.is_some_and(Type::is_float) => {
            let test = match field.name.as_str() {
                "is_finite" => "isfinite",
                "is_infinite" => "isinf",
                "is_nan" => "isnan",
                _ => return Err("unsupported native floating-point classification".into()),
            };
            format!("(!!{test}({}))", expression(input, program, names)?)
        }
        Kind::Field(input, field) if input.ty == Some(Type::String) => {
            let value = expression(input, program, names)?;
            match field.name.as_str() {
                "scalar_count" => format!("scalar_count({value})"),
                "utf8_bytes" => format!("({value}).len"),
                _ => return Err("unknown string measure".into()),
            }
        }
        Kind::Record(_) | Kind::Field(..) => return Err("unsupported native record".into()),
        Kind::Number(n) if expr.ty.is_some_and(Type::is_signed) => match n.to_i64() {
            Some(i64::MIN) => "INT64_MIN".into(),
            Some(value) => format!("({value}LL)"),
            None => return Err("native literal outside i64".into()),
        },
        Kind::Number(n) => format!(
            "UINT64_C({})",
            n.to_u64().ok_or("native literal outside u64")?
        ),
        Kind::Bool(v) => if *v { "1" } else { "0" }.into(),
        Kind::Name(n) => names.get(n).ok_or("unbound native name")?.clone(),
        Kind::Construct(case, payload) => {
            let value = match payload {
                Some(v) => expression(v, program, names)?,
                None => "0".into(),
            };
            format!("((Tagged){{{},{value}}})", case.tag())
        }
        Kind::Match(input, arms) => {
            let var = format!("m{}", expr.start);
            let value = expression(input, program, names)?;
            let arm = |i: usize| {
                let mut local = names.clone();
                if let Some(name) = &arms[i].binding {
                    local.insert(name.clone(), format!("{var}.payload"));
                }
                expression(&arms[i].body, program, &local)
            };
            format!(
                "({{ Tagged {var}={value}; {var}.tag ? {} : {}; }})",
                arm(1)?,
                arm(0)?
            )
        }
        Kind::Not(a) => format!("(!{})", expression(a, program, names)?),
        Kind::Neg(a) if expr.ty.is_some_and(Type::is_float) => {
            format!("(-{})", expression(a, program, names)?)
        }
        Kind::Neg(a) => checked(
            expr.ty.unwrap(),
            format!("-(__int128){}", expression(a, program, names)?),
        ),
        Kind::Decimal(_, bits) => match expr.ty {
            Some(Type::F32) => format!("from_f32(UINT32_C({bits}))"),
            Some(Type::F64) => format!("from_f64(UINT64_C({bits}))"),
            _ => return Err("untyped floating-point literal".into()),
        },
        Kind::String(text) => {
            let bytes: String = text.bytes().map(|b| format!("\\x{b:02x}")).collect();
            format!(
                "((gilt_utf8){{(const uint8_t *)\"{bytes}\", {}}})",
                text.len()
            )
        }
        Kind::Slice(input, start, count) => format!(
            "text_slice({},{},{})",
            expression(input, program, names)?,
            expression(start, program, names)?,
            expression(count, program, names)?
        ),
        Kind::Convert(ty, _, operand) if operand.ty.is_some_and(Type::is_float) => format!(
            "(({})reading_byte({}, {}, {}))",
            c_type(*ty),
            expression(operand, program, names)?,
            minimum(Some(*ty)),
            limit(Some(*ty))
        ),
        Kind::Convert(ty, _, operand) => checked(*ty, expression(operand, program, names)?),
        Kind::If(c, a, b) => format!(
            "({} ? {} : {})",
            expression(c, program, names)?,
            expression(a, program, names)?,
            expression(b, program, names)?
        ),
        Kind::Call(name, args) => {
            let index = program
                .functions
                .iter()
                .position(|f| &f.name == name)
                .ok_or("unknown callee")?;
            format!(
                "f{index}({})",
                args.iter()
                    .map(|a| expression(a, program, names))
                    .collect::<Result<Vec<_>, _>>()?
                    .join(",")
            )
        }
        Kind::Binary(op, a, b) => {
            let left = expression(a, program, names)?;
            let right = expression(b, program, names)?;
            if a.ty == Some(Type::String) {
                match op.as_str() {
                    "+" => format!("text_concat({left},{right})"),
                    "==" => format!("text_equal({left},{right})"),
                    "!=" => format!("(!text_equal({left},{right}))"),
                    _ => return Err("unsupported native string operator".into()),
                }
            } else if let Some(arithmetic_op) = Arithmetic::parse(op) {
                let ty = expr.ty.ok_or("untyped native arithmetic")?;
                if ty.is_float() {
                    if op == "%" {
                        return Err("unsupported native floating-point remainder".into());
                    }
                    format!("({left} {op} {right})")
                } else if ty.is_signed() {
                    let right = if matches!(op.as_str(), "/" | "%") {
                        format!("divisor({right})")
                    } else {
                        right
                    };
                    checked(ty, format!("((__int128){left} {op} {right})"))
                } else {
                    arithmetic(arithmetic_op, left, right, limit(Some(ty)))
                }
            } else if ["==", "!=", "<", "<=", ">", ">=", "&&", "||"].contains(&op.as_str()) {
                format!("({left} {op} {right})")
            } else {
                return Err("unsupported native operator".into());
            }
        }
    })
}

fn c_type(t: Type) -> &'static str {
    if t == Type::F32 {
        "float"
    } else if t == Type::F64 {
        "double"
    } else if t == Type::String {
        "gilt_utf8"
    } else if t.cases().is_some() {
        "Tagged"
    } else if t.is_signed() {
        "int64_t"
    } else {
        "uint64_t"
    }
}

fn checked(ty: Type, value: String) -> String {
    format!(
        "(({})checked({}, {}, {}))",
        c_type(ty),
        value,
        minimum(Some(ty)),
        limit(Some(ty))
    )
}

fn minimum(t: Option<Type>) -> &'static str {
    match t {
        Some(Type::I8) => "INT8_MIN",
        Some(Type::I16) => "INT16_MIN",
        Some(Type::I32) => "INT32_MIN",
        Some(Type::I64) => "INT64_MIN",
        _ => "0",
    }
}

fn limit(t: Option<Type>) -> &'static str {
    match t {
        None => "0",
        Some(Type::Bool) => "1",
        Some(Type::I8) => "INT8_MAX",
        Some(Type::I16) => "INT16_MAX",
        Some(Type::I32) => "INT32_MAX",
        Some(Type::I64) => "INT64_MAX",
        Some(Type::U8) => "255",
        Some(Type::U16) => "UINT16_MAX",
        Some(Type::U32) => "UINT32_MAX",
        Some(Type::U64) => "UINT64_MAX",
        _ => unreachable!(),
    }
}

pub(crate) fn check_integers(program: &Program, operation: &str) -> Result<(), crate::Diagnostic> {
    program.reject_strings(operation)?;
    check_library(program, operation)
}

pub(crate) fn check_library(program: &Program, operation: &str) -> Result<(), crate::Diagnostic> {
    program.check_integer_widths(operation, Type::ADDITIONAL_WIDTHS, true)
}

fn export_error(d: crate::Diagnostic) -> String {
    format!("{} at bytes {}..{}", d.message, d.start, d.end)
}

pub(crate) fn functions(program: &Program, mut c: String) -> Result<String, String> {
    if let Some(expr) = engine::unsupported_float_conversion(program)
        && let Kind::Convert(to, _, input) = &expr.kind
    {
        return Err(format!(
            "unsupported native conversion from `{}` to `{to}` at bytes {}..{}",
            input.ty.unwrap(),
            expr.start,
            expr.end
        ));
    }
    program
        .require_builtin_types("native export")
        .and_then(|_| check_library(program, "native export"))
        .map_err(export_error)?;
    let _emit = profile::span("native.emit");
    c.push_str(include_str!("native_arithmetic.c"));
    if program.uses_floats() {
        c.push_str(include_str!("native_float.c"));
    }
    for (i, f) in program.functions.iter().enumerate() {
        c.push_str(&format!(
            "static {} f{i}({});\n",
            c_type(f.returns),
            if f.params.is_empty() {
                "void".into()
            } else {
                f.params
                    .iter()
                    .map(|(_, ty)| c_type(*ty))
                    .collect::<Vec<_>>()
                    .join(",")
            }
        ));
    }
    for (i, f) in program.functions.iter().enumerate() {
        if let Some(function) = ByteFunction::lower(f) {
            c.push_str(&format!(
                "static uint64_t f{i}(uint64_t a0) {{ return {}; }}\n",
                byte_expression(&function.body)
            ));
            continue;
        }
        let names = f
            .params
            .iter()
            .enumerate()
            .map(|(i, (name, _))| (name.clone(), format!("a{i}")))
            .collect();
        let args = if f.params.is_empty() {
            "void".into()
        } else {
            f.params
                .iter()
                .enumerate()
                .map(|(i, (_, ty))| format!("{} a{i}", c_type(*ty)))
                .collect::<Vec<_>>()
                .join(",")
        };
        c.push_str(&format!("static {} f{i}({args}) {{ ", c_type(f.returns)));
        let result = if let Some(t) = engine::tail(f) {
            let guard = expression(t.guard, program, &names)?;
            c.push_str(&format!(
                "while ({}({guard})) {{ ",
                if t.when { "" } else { "!" }
            ));
            for (j, arg) in t.args.iter().enumerate() {
                c.push_str(&format!(
                    "{} next{j}={}; ",
                    c_type(f.params[j].1),
                    expression(arg, program, &names)?
                ));
            }
            c.push_str(&format!("if(next{0}>=a{0}) trap(); ", t.measure));
            for j in 0..t.args.len() {
                c.push_str(&format!("a{j}=next{j}; "));
            }
            c.push_str("} ");
            t.base
        } else {
            &f.body
        };
        c.push_str(&format!(
            "return {}; }}\n",
            expression(result, program, &names)?
        ));
    }
    Ok(c)
}

pub fn emit_library(program: &Program) -> Result<(String, String), String> {
    let strings = program.first_string.is_some();
    let mut header = String::from("#include <stdint.h>\n");
    let mut c = String::from(
        "#include <setjmp.h>\nstatic _Thread_local jmp_buf failure;\nstatic _Noreturn void trap(void) { longjmp(failure, 1); }\n",
    );
    if strings {
        header.push_str(include_str!("native_strings.h"));
        c.push_str(&header);
        c.push_str(include_str!("native_strings.c"));
    }
    let floats = program.uses_floats();
    if floats {
        c.push_str("#include <xmmintrin.h>\n");
    }
    let mut c = functions(program, c)?;
    for (i, f) in program.functions.iter().enumerate() {
        if f.returns.cases().is_some() || f.params.iter().any(|(_, t)| t.cases().is_some()) {
            return Err(format!(
                "native C library requires scalar parameters and results in {}",
                f.name
            ));
        }
        if !f
            .name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(format!("unsupported native C library name: {}", f.name));
        }
        let mut signature = format!("int32_t gilt_c_v1_{}(", f.name);
        let mut checks = String::new();
        if floats {
            checks.push_str("if((_mm_getcsr() & 0xffc0) != _MM_MASK_MASK) return 1;\n");
        }
        let mut args = Vec::new();
        for (j, (_, ty)) in f.params.iter().enumerate() {
            signature.push_str(&format!("{} a{j}, ", c_type(*ty)));
            args.push(format!("a{j}"));
            if *ty == Type::String {
                checks.push_str(&format!("if(!valid_utf8(a{j})) return 1;\n"));
                continue;
            }
            if ty.is_signed() && *ty != Type::I64 {
                checks.push_str(&format!("if(a{j}<{}) return 1;\n", minimum(Some(*ty))));
            }
            if !ty.is_float() && !matches!(ty, Type::I64 | Type::U64) {
                checks.push_str(&format!("if(a{j}>{}) return 1;\n", limit(Some(*ty))));
            }
        }
        signature.push_str(&format!("{} *out)", c_type(f.returns)));
        header.push_str(&format!("{signature};\n"));
        c.push_str(&format!("{signature} {{\nif(!out) return 1;\n{checks}"));
        if strings {
            c.push_str("switch(setjmp(failure)) {\ncase 0: break;\ncase 2: clear_text(); return 2;\ndefault: clear_text(); return 3;\n}\n");
        } else {
            c.push_str("if(setjmp(failure)) return 3;\n");
        }
        let call = format!("f{i}({})", args.join(","));
        if f.returns == Type::String {
            c.push_str(&format!("*out=own_text({call});\n"));
        } else {
            c.push_str(&format!("*out={call};\n"));
        }
        if strings {
            c.push_str("clear_text();\n");
        }
        c.push_str("return 0;\n}\n");
    }
    Ok((c, header))
}

pub fn emit(program: &Program) -> Result<String, String> {
    program
        .reject_strings("native export")
        .map_err(export_error)?;
    let mut c = functions(
        program,
        String::from(
            "#define _POSIX_C_SOURCE 200809L\n#include <stdio.h>\n#include <stdlib.h>\nstatic _Noreturn void trap(void) { exit(3); }\n",
        ),
    )?;
    c.push_str(include_str!("native_io.c"));
    if program.uses_floats() {
        c.push_str(include_str!("native_float_io.c"));
    }
    c.push_str("int main(void) { __int128 f; while(number(&f,0,UINT64_MAX)) { __int128 result; switch(f) {\n");
    for (i, f) in program.functions.iter().enumerate() {
        c.push_str(&format!("case {i}: {{\n"));
        for (j, (_, ty)) in f.params.iter().enumerate() {
            if ty.is_float() {
                let width = if *ty == Type::F32 { 32 } else { 64 };
                c.push_str(&format!(
                    "{} a{j}=from_f{width}(read_bits({width}));\n",
                    c_type(*ty)
                ));
                continue;
            }
            if let Some([(_, a), (_, b)]) = ty.cases() {
                c.push_str(&format!("Tagged a{j}; if(!number(&a{j}.tag,0,1) || !number(&a{j}.payload,a{j}.tag ? {} : {},a{j}.tag ? {} : {})) return 4;\n",minimum(b),minimum(a),limit(b),limit(a)));
                continue;
            }
            if *ty == Type::Int {
                return Err("unresolved native parameter".into());
            }
            let max = limit(Some(*ty));
            let min = minimum(Some(*ty));
            c.push_str(&format!(
                "__int128 a{j}; if(!number(&a{j},{min},{max})) return 4;\n"
            ));
        }
        let args = (0..f.params.len())
            .map(|j| format!("a{j}"))
            .collect::<Vec<_>>()
            .join(",");
        if f.returns.is_float() {
            let width = if f.returns == Type::F32 { 32 } else { 64 };
            c.push_str(&format!("answer_f{width}(f{i}({args})); continue; }}\n"));
        } else if f.returns.cases().is_some() {
            c.push_str(&format!("Tagged r=f{i}({args}); putchar_unlocked('0'+r.tag); putchar_unlocked(' '); result=r.payload; break; }}\n"));
        } else {
            c.push_str(&format!("result=f{i}({args}); break; }}\n"));
        }
    }
    c.push_str("default: return 4; } answer(result); } return ferror(stdin) || fflush(stdout) || ferror(stdout); }\n");
    Ok(c)
}

#[derive(Debug, Serialize)]
pub struct NativeReport {
    pub status: &'static str,
    pub method: &'static str,
    pub admitted_cases: usize,
    pub source_sha256: String,
    pub c_sha256: String,
    pub binary_sha256: String,
    pub inputs_sha256: String,
    pub outputs_sha256: String,
    pub trust: Vec<&'static str>,
}
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn run(mut command: Command) -> Result<(), String> {
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    match child
        .wait_timeout(Duration::from_secs(30))
        .map_err(|e| e.to_string())?
    {
        Some(status) if status.success() => Ok(()),
        Some(status) => Err(format!("native subprocess failed: {status}")),
        None => {
            let _ = child.kill();
            let _ = child.wait();
            Err("native subprocess timed out".into())
        }
    }
}

pub fn compile(c_path: &Path, binary: &Path, log: &Path) -> Result<(), String> {
    compile_with(c_path, binary, log, &["-O1"])
}

pub fn compile_library(c_path: &Path, binary: &Path, log: &Path) -> Result<(), String> {
    compile_with(c_path, binary, log, &["-O1", "-fPIC", "-shared"])
}

pub fn compile_runtime(c_path: &Path, binary: &Path, log: &Path) -> Result<(), String> {
    let text = fs::read_to_string(c_path).map_err(|e| e.to_string())?;
    let http = text
        .lines()
        .take_while(|line| line.starts_with("#define "))
        .any(|line| line == "#define GILT_STREAM_HTTP");
    compile_runtime_with_limits(c_path, binary, log, &Default::default(), http, None)
}

pub fn compile_runtime_with_limits(
    c_path: &Path,
    binary: &Path,
    log: &Path,
    limits: &std::collections::BTreeMap<&str, u64>,
    http: bool,
    binding: Option<&crate::runtime::NativeLibrary>,
) -> Result<(), String> {
    let defines = limits
        .iter()
        .map(|(name, value)| format!("-DGILT_IO_{}={value}ULL", name.to_ascii_uppercase()))
        .collect::<Vec<_>>();
    let mut flags = vec!["-O2"];
    flags.extend(defines.iter().map(String::as_str));
    compile_linked(c_path, binary, log, &flags, http, binding)
}

fn compile_with(c_path: &Path, binary: &Path, log: &Path, flags: &[&str]) -> Result<(), String> {
    compile_linked(c_path, binary, log, flags, false, None)
}

fn compile_linked(
    c_path: &Path,
    binary: &Path,
    log: &Path,
    flags: &[&str],
    http: bool,
    binding: Option<&crate::runtime::NativeLibrary>,
) -> Result<(), String> {
    let mut compile = Command::new("gcc");
    compile
        .args(["-std=c11", "-pipe", "-s"])
        .args(flags)
        .arg(c_path)
        .arg("-o")
        .arg(binary);
    if let Some(binding) = binding {
        binding.link(
            binary.parent().ok_or("missing output directory")?,
            &mut compile,
        )?;
    }
    if flags.contains(&"-O2") {
        let text = fs::read_to_string(c_path).map_err(|e| e.to_string())?;
        if http {
            compile.args(["-pthread", "-lcurl"]);
        }
        let features = text.strip_prefix("#define GILT_REGEX\n");
        if features.is_some() {
            compile.arg("-lpcre2-8");
        }
        if features
            .unwrap_or(&text)
            .starts_with("#define GILT_PARALLEL\n")
        {
            compile.arg("-fopenmp");
        }
    }
    compile
        .stdout(Stdio::null())
        .stderr(File::create(log).map_err(|e| e.to_string())?);
    let _build = profile::span("native.compile");
    run(compile)?;
    if let Some(binding) = binding {
        binding.check_dependency(binary)?;
    }
    Ok(())
}

fn wire(value: &Value) -> String {
    match value {
        Value::String(_) => unreachable!("strings have no native representation"),
        Value::F32(bits) => {
            let bits = if f32::from_bits(*bits).is_nan() {
                0x7fc00000
            } else {
                *bits
            };
            format!(r#"{{"type":"f32","bits":"0x{bits:08x}"}}"#)
        }
        Value::F64(bits) => {
            let bits = if f64::from_bits(*bits).is_nan() {
                0x7ff8000000000000
            } else {
                *bits
            };
            format!(r#"{{"type":"f64","bits":"0x{bits:016x}"}}"#)
        }
        Value::Record(..) => unreachable!("records have no native representation"),
        Value::Bool(v) => u8::from(*v).to_string(),
        Value::Number(n) => n.to_string(),
        Value::Tagged(case, payload) => format!(
            "{} {}",
            case.tag(),
            payload.as_deref().map_or_else(|| "0".into(), wire)
        ),
    }
}

/// Candidate override is for mutation validation of trusted generated C, not untrusted code.
pub fn validate(source: &str, out: &Path, candidate: Option<&str>) -> Result<NativeReport, String> {
    profile::count("native.source_bytes", source.len());
    let source_report = crate::check(source, true);
    if source_report.status != "passed" {
        let mut error = String::from("source verification failed");
        for d in source_report.diagnostics {
            error.push('\n');
            error.push_str(&serde_json::to_string(&d).map_err(|e| e.to_string())?);
            if let Some(expr) = source.get(d.start..d.end).filter(|s| !s.is_empty()) {
                error.push_str(&format!("\n  expression: {expr:?}"));
            }
        }
        return Err(error);
    }
    let mut program = syntax::parse(source).map_err(|e| e.message)?;
    engine::validate(&mut program).map_err(|e| e.message)?;
    if program.functions.is_empty() {
        return Err("native validation requires at least one function".into());
    }
    let emitted = emit(&program)?;
    let c = candidate.unwrap_or(&emitted);
    profile::count("native.c_bytes", c.len());
    let corpus = profile::span("native.corpus");
    let mut inputs = String::new();
    let mut expected = String::new();
    let mut admitted_cases = 0;
    for (index, function) in program.functions.iter().enumerate() {
        let sizes = function
            .params
            .iter()
            .map(|(_, t)| engine::cardinality(&program, *t).ok_or("unsupported native domain"))
            .collect::<Result<Vec<_>, _>>()?;
        let count = sizes
            .iter()
            .try_fold(1usize, |n, s| n.checked_mul(*s))
            .ok_or("native domain overflow")?;
        if count > engine::MAX_CASES {
            return Err("native domain exceeds 65536".into());
        }
        for mut ordinal in 0..count {
            let mut env = BTreeMap::new();
            let mut args = Vec::new();
            for ((name, ty), size) in function.params.iter().zip(&sizes) {
                let value = engine::enumerate(&program, *ty, ordinal % size);
                ordinal /= size;
                args.push(wire(&value));
                env.insert(name.clone(), value);
            }
            if !engine::admitted(function, &env, &program).map_err(|e| e.message)? {
                continue;
            }
            let result = engine::execute(function, &mut env, &program).map_err(|e| e.message)?;
            let value = wire(&result);
            inputs.push_str(&format!("{index} {}\n", args.join(" ")));
            expected.push_str(&format!("{value}\n"));
            admitted_cases += 1;
        }
    }
    drop(corpus);
    profile::count("native.admitted_cases", admitted_cases);
    profile::count("native.input_bytes", inputs.len());
    fs::create_dir(out).map_err(|e| e.to_string())?;
    let out = out.canonicalize().map_err(|e| e.to_string())?;
    let c_path = out.join("program.c");
    fs::write(out.join("source.gilt"), source).map_err(|e| e.to_string())?;
    let binary = out.join("program");
    fs::write(&c_path, c).map_err(|e| e.to_string())?;
    fs::write(out.join("inputs.txt"), &inputs).map_err(|e| e.to_string())?;
    fs::write(out.join("expected.txt"), &expected).map_err(|e| e.to_string())?;
    compile(&c_path, &binary, &out.join("compiler.log"))?;
    let binary_bytes = fs::read(&binary).map_err(|e| e.to_string())?;
    profile::count("native.binary_bytes", binary_bytes.len());
    let mut execute = Command::new(&binary);
    execute
        .stdin(File::open(out.join("inputs.txt")).map_err(|e| e.to_string())?)
        .stdout(File::create(out.join("actual.txt")).map_err(|e| e.to_string())?)
        .stderr(Stdio::null());
    let execution = profile::span("native.execute");
    run(execute)?;
    drop(execution);
    let _compare = profile::span("native.compare_and_report");
    let actual = fs::read(out.join("actual.txt")).map_err(|e| e.to_string())?;
    if actual != expected.as_bytes() {
        return Err("native output mismatch; artifact rejected".into());
    }
    if fs::read(&binary).map_err(|e| e.to_string())? != binary_bytes {
        return Err("native artifact changed during validation".into());
    }
    let report = NativeReport {
        status: "passed",
        method: "exhaustive-native-execution-validation",
        admitted_cases,
        source_sha256: digest(source.as_bytes()),
        c_sha256: digest(c.as_bytes()),
        binary_sha256: digest(&binary_bytes),
        inputs_sha256: digest(inputs.as_bytes()),
        outputs_sha256: digest(&actual),
        trust: vec![
            "parser, type checker, BigInt interpreter, enumerator and comparison harness",
            "host OS/hardware and deterministic execution environment",
            "finite admitted domains only; no claim for rejected inputs, future recompilation, different hosts or independent SMT certificates",
        ],
    };
    fs::write(
        out.join("report.json"),
        serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(report)
}
