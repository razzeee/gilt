use super::evidence;
use gilt::{
    baseline,
    syntax::{Expr, Function, Kind, Program, Type},
};
use serde_json::json;
use std::{collections::BTreeMap, fs, path::Path, process::Command};

const HEADER: &str = "#include <stdint.h>
#include <stddef.h>
#define GILT_V2_OK 0
#define GILT_V2_INVALID_ARGUMENT 1
#define GILT_V2_CHECK_FAILED 2
uint32_t gilt_abi_version(void);
";

type Names = BTreeMap<String, String>;

struct Emitter<'a> {
    program: &'a Program,
    layouts: Vec<(Type, usize)>,
    checks: String,
    code: String,
    next: usize,
}

impl Emitter<'_> {
    fn layout(&mut self, ty: Type) -> Result<(usize, usize), String> {
        if let Some(id) = self.layouts.iter().position(|(t, _)| *t == ty) {
            return Ok((id, self.layouts[id].1));
        }
        let mut check = String::new();
        let size = match ty {
            Type::Record(i) => {
                let mut offset = 0;
                for field in &self.program.records[i].fields {
                    let (id, size) = self.layout(field.value)?;
                    check.push_str(&format!("if (!valid{id}(p+{offset})) return 0;\n"));
                    offset += size;
                }
                offset
            }
            Type::Bool | Type::U8 | Type::U64 => {
                if ty != Type::U64 {
                    let max = if ty == Type::Bool { 1 } else { 255 };
                    check.push_str(&format!("if (*p > {max}) return 0;\n"));
                }
                1
            }
            Type::I8 | Type::I16 | Type::I32 | Type::I64 | Type::U16 | Type::U32 => {
                return Err(format!("unsupported native v2 type `{ty}`"));
            }
            Type::Int => return Err("unsupported native v2 specification integer".into()),
            Type::String => return Err("unsupported native v2 string".into()),
            Type::F32 | Type::F64 | Type::Decimal => {
                return Err(format!("unsupported native v2 {ty}"));
            }
            Type::Enum(_) | Type::Option(_) | Type::Result(..) => {
                let mut size = 1;
                let mut cases = String::new();
                for case in ty.variants(&self.program.enums) {
                    cases.push_str(&format!("case {}:\n", case.tag()));
                    let mut used = 1;
                    if let Some(payload) = case.payload(ty) {
                        let (id, words) = self.layout(payload)?;
                        used += words;
                        cases.push_str(&format!("if (!valid{id}(p+1)) return 0;\n"));
                    }
                    cases.push_str(&format!("used = {used}; break;\n"));
                    size = size.max(used);
                }
                check.push_str(&format!("size_t used;\nswitch (*p) {{\n{cases}default: return 0;\n}}\nwhile (used < {size}) if (p[used++]) return 0;\n"));
                size
            }
        };
        if !(1..=1024).contains(&size) {
            return Err("native v2 values require 1 to 1024 words".into());
        }
        let id = self.layouts.len();
        self.layouts.push((ty, size));
        self.checks.push_str(&format!(
            "static int valid{id}(const uint64_t *p) {{\n{check}return 1;\n}}\n"
        ));
        Ok((id, size))
    }

    fn offset(&mut self, record: usize, name: &str) -> Result<usize, String> {
        let mut offset = 0;
        for field in &self.program.records[record].fields {
            if field.name == name {
                return Ok(offset);
            }
            offset += self.layout(field.value)?.1;
        }
        Err(format!("unknown field {name}"))
    }

    fn copy(&mut self, dest: &str, value: &Expr, names: &Names) -> Result<(), String> {
        let src = self.expr(value, names)?;
        let size = self.layout(value.ty.unwrap())?.1;
        self.code.push_str(&format!(
            "memcpy({dest}, {src}, {size} * sizeof(uint64_t));\n"
        ));
        Ok(())
    }

    fn expr(&mut self, expr: &Expr, names: &Names) -> Result<String, String> {
        let ty = expr.ty.unwrap();
        let (_, size) = self.layout(ty)?;
        let v = format!("v{}", self.next);
        self.next += 1;
        if !matches!(expr.kind, Kind::Name(_)) {
            self.code
                .push_str(&format!("uint64_t {v}[{size}] = {{0}};\n"));
        }
        match &expr.kind {
            Kind::Name(name) => return Ok(names[name].clone()),
            Kind::Construct(case, payload) => {
                self.code.push_str(&format!("*{v} = {};\n", case.tag()));
                if let Some(payload) = payload {
                    self.copy(&format!("{v}+1"), payload, names)?;
                }
            }
            Kind::Match(input, arms) => {
                let src = self.expr(input, names)?;
                self.code.push_str(&format!("switch (*{src}) {{\n"));
                for (tag, arm) in arms.iter().enumerate() {
                    let mut local = names.clone();
                    if let Some(name) = &arm.binding {
                        local.insert(name.clone(), format!("({src}+1)"));
                    }
                    self.code.push_str(&format!("case {tag}: {{\n"));
                    self.copy(&v, &arm.body, &local)?;
                    self.code.push_str("break;\n}\n");
                }
                self.code
                    .push_str("default: return GILT_V2_CHECK_FAILED;\n}\n");
            }
            Kind::Number(n) => self.code.push_str(&format!("*{v} = UINT64_C({n});\n")),
            Kind::Bool(b) => self.code.push_str(&format!("*{v} = {};\n", u8::from(*b))),
            Kind::Record(record) => {
                if let Some(base) = &record.base {
                    self.copy(&v, base, names)?;
                }
                for field in &record.fields {
                    let offset = self.offset(record.id, &field.name)?;
                    self.copy(&format!("{v}+{offset}"), &field.value, names)?;
                }
            }
            Kind::Field(input, field) => {
                let Type::Record(id) = input.ty.unwrap() else {
                    unreachable!()
                };
                let offset = self.offset(id, &field.name)?;
                let src = self.expr(input, names)?;
                self.code
                    .push_str(&format!("memcpy({v}, {src}+{offset}, sizeof {v});\n"));
            }
            Kind::If(cond, yes, no) => {
                let c = self.expr(cond, names)?;
                self.code.push_str(&format!("if (*{c}) {{\n"));
                self.copy(&v, yes, names)?;
                self.code.push_str("} else {\n");
                self.copy(&v, no, names)?;
                self.code.push_str("}\n");
            }
            Kind::Call(name, args) => {
                let mut offset = 0;
                for arg in args {
                    offset += self.layout(arg.ty.unwrap())?.1;
                }
                self.code
                    .push_str(&format!("uint64_t a{v}[{}];\n", offset.max(1)));
                offset = 0;
                for arg in args {
                    self.copy(&format!("a{v}+{offset}"), arg, names)?;
                    offset += self.layout(arg.ty.unwrap())?.1;
                }
                self.code.push_str(&format!(
                    "if (gilt_v2_{name}(a{v},{offset},{v},{size})) return GILT_V2_CHECK_FAILED;\n"
                ));
            }
            Kind::Neg(_) => return Err("unsupported signed negation".into()),
            Kind::Decimal(..) => return Err("unsupported floating-point literal".into()),
            Kind::String(_) | Kind::Slice(..) => return Err("unsupported string expression".into()),
            Kind::Convert(..) => return Err("unsupported integer conversion".into()),
            Kind::Not(a) => {
                let a = self.expr(a, names)?;
                self.code.push_str(&format!("*{v} = !*{a};\n"));
            }
            Kind::Binary(op, a, b) => {
                let left = self.expr(a, names)?;
                if op == "&&" || op == "||" {
                    let invert = if op == "||" { "!" } else { "" };
                    self.code
                        .push_str(&format!("*{v} = *{left}; if ({invert}*{v}) {{\n"));
                    self.copy(&v, b, names)?;
                    self.code.push_str("}\n");
                } else {
                    let right = self.expr(b, names)?;
                    let max = if ty == Type::U8 { "255" } else { "UINT64_MAX" };
                    let guard = match op.as_str() {
                        "+" => format!("*{left} > {max} - *{right}"),
                        "-" => format!("*{left} < *{right}"),
                        "*" => format!("*{right} && *{left} > {max} / *{right}"),
                        "/" | "%" => format!("!*{right}"),
                        "==" | "!=" => {
                            let words = self.layout(a.ty.unwrap())?.1;
                            self.code.push_str(&format!(
                                "*{v} = memcmp({left},{right},{words} * sizeof(uint64_t)) {op} 0;\n"
                            ));
                            return Ok(v);
                        }
                        "<" | "<=" | ">" | ">=" => String::new(),
                        _ => return Err(format!("unsupported native v2 operator {op}")),
                    };
                    if !guard.is_empty() {
                        self.code
                            .push_str(&format!("if ({guard}) return GILT_V2_CHECK_FAILED;\n"));
                    }
                    self.code
                        .push_str(&format!("*{v} = *{left} {op} *{right};\n"));
                }
            }
        }
        Ok(v)
    }

    fn function(&mut self, f: &Function, header: &mut String) -> Result<serde_json::Value, String> {
        if f.decreases.is_some() || !f.requires.is_empty() || !f.ensures.is_empty() {
            return Err(format!(
                "native v2 does not support contracts or recursion in {}",
                f.name
            ));
        }
        let symbol = format!("gilt_v2_{}", f.name);
        let signature = format!(
            "int32_t {symbol}(const uint64_t *input, size_t input_words, uint64_t *output, size_t output_words)"
        );
        let mut names = Names::new();
        let mut inputs = 0;
        let mut checks = String::new();
        for (name, ty) in &f.params {
            let (id, size) = self.layout(*ty)?;
            names.insert(name.clone(), format!("(input+{inputs})"));
            checks.push_str(&format!(
                "if (!valid{id}(input+{inputs})) return GILT_V2_INVALID_ARGUMENT;\n"
            ));
            inputs += size;
        }
        let (id, outputs) = self.layout(f.returns)?;
        header.push_str(&format!("#define GILT_V2_INPUT_WORDS_{0} {inputs}\n#define GILT_V2_OUTPUT_WORDS_{0} {outputs}\n{signature};\n", f.name));
        self.code.push_str(&format!("{signature} {{
if ((input_words && !input) || !output || input_words != {inputs} || output_words != {outputs}) return GILT_V2_INVALID_ARGUMENT;
{checks}"));
        let result = self.expr(&f.body, &names)?;
        self.code.push_str(&format!(
            "if (!valid{id}({result})) return GILT_V2_CHECK_FAILED;
memmove(output, {result}, {outputs} * sizeof(uint64_t));
return GILT_V2_OK;
}}\n"
        ));
        Ok(json!({"symbol":symbol,"input_words":inputs,"output_words":outputs}))
    }
}

pub(crate) fn build(
    source: &str,
    program: &Program,
    out: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    if !super::DIRECT {
        return Err("runtime sharedlib requires Linux x86-64".into());
    }
    if out.is_symlink() || out.try_exists()? {
        return Err("runtime output must be a new directory".into());
    }
    program
        .require_non_generic_functions("native sharedlib")
        .map_err(|d| d.message)?;
    if program.functions.is_empty() {
        return Err("runtime sharedlib requires at least one function".into());
    }
    let mut emitter = Emitter {
        program,
        layouts: vec![],
        checks: String::new(),
        code: String::new(),
        next: 0,
    };
    let mut header = HEADER.to_owned();
    let entries = program
        .functions
        .iter()
        .map(|f| emitter.function(f, &mut header))
        .collect::<Result<Vec<_>, _>>()?;
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let temp = tempfile::tempdir_in(parent)?;
    let dir = temp.path();
    fs::write(dir.join("program.h"), header)?;
    fs::write(
        dir.join("program.c"),
        format!(
            "#include \"program.h\"\n#include <string.h>\nuint32_t gilt_abi_version(void) {{ return 2; }}\n{}{}",
            emitter.checks, emitter.code
        ),
    )?;
    let gcc = Command::new("gcc")
        .current_dir(dir)
        .args([
            "-std=c11",
            "-fPIC",
            "-shared",
            "-Wl,-Bsymbolic-functions",
            "program.c",
            "-o",
            "libprogram.so",
        ])
        .output()?;
    if !gcc.status.success() {
        return Err(format!("native sharedlib: {}", String::from_utf8_lossy(&gcc.stderr)).into());
    }
    let artifact = |path| evidence::artifact(dir, path, "native", "c", "x86_64-linux-sysv-gilt-v2");
    let mut library = artifact("libprogram.so")?;
    library["entry_points"] = entries.into();
    let mut report = json!({"target":"native","source_sha256":baseline::hash(source),"baseline_sha256":null,"source_proof":null,"evidence_kind":"runtime-checks-only","executables_validated":false});
    evidence::write(dir, &mut report, vec![library, artifact("program.h")?])?;
    super::publish(dir, out)?;
    println!("{report}");
    Ok(())
}
