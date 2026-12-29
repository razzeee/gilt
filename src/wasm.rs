use gilt::syntax::{Expr, Kind, Program, Type};
use num_traits::ToPrimitive;
use std::collections::BTreeMap;

mod strings;
mod values;
use strings::Helper;
use values::layout;

fn uint(bytes: &mut Vec<u8>, mut n: usize) {
    while n >= 128 {
        bytes.push(n as u8 | 128);
        n >>= 7;
    }
    bytes.push(n as u8);
}

fn constant(bytes: &mut Vec<u8>, wide: bool, value: u64) {
    bytes.push(if wide { 0x42 } else { 0x41 });
    signed(
        bytes,
        if wide {
            value as i64
        } else {
            value as i32 as i64
        },
    );
}

fn signed(bytes: &mut Vec<u8>, mut n: i64) {
    while !(-64..64).contains(&n) {
        bytes.push(n as u8 | 128);
        n >>= 7;
    }
    bytes.push(n as u8 & 127);
}

fn blob(out: &mut Vec<u8>, bytes: &[u8]) {
    uint(out, bytes.len());
    out.extend(bytes);
}

fn ty(t: Type) -> u8 {
    match t {
        Type::I64 | Type::U64 => 0x7e,
        Type::I8 | Type::I16 | Type::I32 | Type::U8 | Type::U16 | Type::U32 | Type::Bool => 0x7f,
        Type::F32 => 0x7d,
        Type::F64 => 0x7c,
        Type::Int | Type::String | Type::Decimal => unreachable!(),
        _ => {
            if t.cases()
                .unwrap()
                .iter()
                .any(|(_, v)| v.is_some_and(|t| ty(t) == 0x7e))
            {
                0x7e
            } else {
                0x7f
            }
        }
    }
}

fn local(out: &mut Vec<u8>, i: usize) {
    out.push(0x20);
    uint(out, i);
}

struct Code<'a> {
    program: &'a Program,
    checked: bool,
    blocks: &'a mut Vec<Vec<u8>>,
    bindings: BTreeMap<String, usize>,
    params: usize,
    locals: Vec<u8>,
    literals: &'a mut Vec<u8>,
}

impl Code<'_> {
    fn branch(&mut self, out: &mut Vec<u8>, t: Type) {
        out.push(0x04);
        let slots = layout(self.program, t);
        if slots.len() != 1 {
            let index = self
                .blocks
                .iter()
                .position(|b| *b == slots)
                .unwrap_or_else(|| {
                    self.blocks.push(slots);
                    self.blocks.len() - 1
                });
            signed(out, (self.program.functions.len() + index) as i64);
        } else {
            out.push(slots[0]);
        }
    }
    fn emit(&mut self, out: &mut Vec<u8>, e: &Expr) {
        let t = e.ty.unwrap();
        match &e.kind {
            Kind::Record(record) => self.record(out, record),
            Kind::Field(input, field) if input.ty.is_some_and(Type::is_float) => {
                let double = input.ty == Some(Type::F64);
                if field.name == "is_nan" {
                    let slot = self.save(out, input);
                    local(out, slot);
                    local(out, slot);
                    out.push(if double { 0x62 } else { 0x5c });
                } else {
                    self.emit(out, input);
                    if double {
                        out.extend([0x99, 0x44]);
                        out.extend(f64::INFINITY.to_le_bytes());
                    } else {
                        out.extend([0x8b, 0x43]);
                        out.extend(f32::INFINITY.to_le_bytes());
                    }
                    let ops = match field.name.as_str() {
                        "is_finite" => [0x5d, 0x63],
                        "is_infinite" => [0x5b, 0x61],
                        _ => unreachable!(),
                    };
                    out.push(ops[usize::from(double)]);
                }
            }
            Kind::Field(input, field) if input.ty == Some(Type::String) => {
                let slot = self.save(out, input);
                if field.name == "scalar_count" {
                    local(out, slot);
                    local(out, slot);
                    local(out, slot + 1);
                    out.push(0x6a);
                    constant(out, true, u64::MAX);
                    Helper::Scan.call(out, self.program.functions.len());
                    out.push(0x21);
                    uint(out, slot + 1);
                    out.push(0x1a);
                }
                local(out, slot + 1);
                out.push(0xad);
            }
            Kind::Field(input, field) => {
                let slot = self.save(out, input);
                let Type::Record(id) = input.ty.unwrap() else {
                    unreachable!()
                };
                let offset = self.program.records[id]
                    .fields
                    .iter()
                    .take_while(|f| f.name != field.name)
                    .map(|f| layout(self.program, f.value).len())
                    .sum::<usize>();
                self.load(out, slot + offset, t);
            }
            Kind::Number(n) => constant(
                out,
                ty(t) == 0x7e,
                n.to_u64().unwrap_or_else(|| n.to_i64().unwrap() as u64),
            ),
            Kind::Bool(b) => constant(out, false, u64::from(*b)),
            Kind::Name(name) => {
                let i = self.bindings[name];
                self.load(out, i, t);
            }
            Kind::Construct(case, payload) if matches!(t, Type::Enum(_)) => {
                constant(out, false, case.tag() as u64);
                for variant in t.variants(&self.program.enums) {
                    if let Some(ty) = variant.payload(t) {
                        if variant.tag() == case.tag() {
                            self.emit(out, payload.as_ref().unwrap());
                        } else {
                            for slot in layout(self.program, ty) {
                                constant(out, slot == 0x7e, 0);
                            }
                        }
                    }
                }
            }
            Kind::Construct(case, payload) => {
                constant(out, false, case.tag() as u64);
                if let Some(value) = payload {
                    self.emit(out, value);
                    if ty(t) == 0x7e {
                        extend(out, value.ty.unwrap());
                    }
                } else {
                    constant(out, ty(t) == 0x7e, 0);
                }
            }
            Kind::Match(input, arms) => {
                let tag = self.save(out, input);
                let union = input.ty.unwrap();
                let mut slot = tag + 1;
                for (i, arm) in arms.iter().enumerate() {
                    if i + 1 < arms.len() {
                        local(out, tag);
                        constant(out, false, i as u64);
                        out.push(0x46);
                        self.branch(out, t);
                    }
                    if let Some(name) = &arm.binding {
                        let mut index = slot;
                        if union.cases().is_some()
                            && ty(union) == 0x7e
                            && ty(arm.payload.unwrap()) == 0x7f
                        {
                            index = self.params + self.locals.len();
                            self.locals.push(0x7f);
                            local(out, slot);
                            out.extend([0xa7, 0x21]);
                            uint(out, index);
                        }
                        self.bindings.insert(name.clone(), index);
                        if matches!(union, Type::Enum(_)) {
                            slot += layout(self.program, arm.payload.unwrap()).len();
                        }
                    }
                    self.emit(out, &arm.body);
                    if let Some(name) = &arm.binding {
                        self.bindings.remove(name);
                    }
                    if i + 1 < arms.len() {
                        out.push(0x05);
                    }
                }
                out.extend(std::iter::repeat_n(0x0b, arms.len() - 1));
            }
            Kind::Call(name, args) => {
                for a in args {
                    self.emit(out, a);
                }
                out.push(0x10);
                uint(
                    out,
                    self.program
                        .functions
                        .iter()
                        .position(|g| g.name == *name)
                        .unwrap(),
                );
            }
            Kind::If(c, a, b) => {
                self.emit(out, c);
                self.branch(out, t);
                self.emit(out, a);
                out.push(0x05);
                self.emit(out, b);
                out.push(0x0b);
            }
            Kind::Neg(a) if t.is_float() => {
                self.emit(out, a);
                out.push(if t == Type::F32 { 0x8c } else { 0x9a });
            }
            Kind::Neg(a) => {
                constant(out, ty(t) == 0x7e, 0);
                if self.checked {
                    let slot = self.save(out, a);
                    local(out, slot);
                    constant(out, ty(t) == 0x7e, t.minimum().to_i64().unwrap() as u64);
                    out.push(if ty(t) == 0x7e { 0x51 } else { 0x46 });
                    trap_if(out);
                    local(out, slot);
                } else {
                    self.emit(out, a);
                }
                out.push(if ty(t) == 0x7e { 0x7d } else { 0x6b });
            }
            Kind::Decimal(_, bits) => {
                if t == Type::F32 {
                    out.push(0x43);
                    out.extend((*bits as u32).to_le_bytes());
                } else {
                    out.push(0x44);
                    out.extend(bits.to_le_bytes());
                }
            }
            Kind::String(s) => {
                constant(out, false, (strings::LITERALS + self.literals.len()) as u64);
                constant(out, false, s.len() as u64);
                self.literals.extend(s.as_bytes());
            }
            Kind::Slice(s, start, count) => {
                self.emit(out, s);
                self.emit(out, start);
                self.emit(out, count);
                Helper::Slice.call(out, self.program.functions.len());
            }
            Kind::Binary(op, a, b) if a.ty == Some(Type::String) => {
                self.emit(out, a);
                self.emit(out, b);
                let helper = if op == "+" {
                    Helper::Join
                } else {
                    Helper::Equal
                };
                helper.call(out, self.program.functions.len());
                if op == "!=" {
                    out.push(0x45);
                }
            }
            Kind::Convert(_, _, a) if a.ty.is_some_and(Type::is_float) => {
                self.emit(out, a);
                out.push(if a.ty == Some(Type::F32) { 0xae } else { 0xb0 });
                self.check_conversion(out, Type::I64, t);
                out.push(0xa7);
            }
            Kind::Convert(_, _, a) => {
                self.emit(out, a);
                extend(out, a.ty.unwrap());
                if self.checked {
                    self.check_conversion(out, a.ty.unwrap(), t);
                }
                if ty(t) == 0x7f {
                    out.push(0xa7);
                }
            }
            Kind::Not(a) => {
                self.emit(out, a);
                out.push(0x45);
            }
            Kind::Binary(op, a, b) if matches!(a.ty, Some(Type::Record(_) | Type::Enum(_))) => {
                let left = self.save(out, a);
                let right = self.save(out, b);
                for (i, slot) in layout(self.program, a.ty.unwrap()).into_iter().enumerate() {
                    local(out, left + i);
                    local(out, right + i);
                    out.push(if slot == 0x7e { 0x51 } else { 0x46 });
                    if i > 0 {
                        out.push(0x71);
                    }
                }
                if op == "!=" {
                    out.push(0x45);
                }
            }
            Kind::Binary(op, a, b) if a.ty.is_some_and(Type::is_float) => {
                self.emit(out, a);
                self.emit(out, b);
                let ops = match op.as_str() {
                    "==" => [0x5b, 0x61],
                    "!=" => [0x5c, 0x62],
                    "<" => [0x5d, 0x63],
                    ">" => [0x5e, 0x64],
                    "<=" => [0x5f, 0x65],
                    ">=" => [0x60, 0x66],
                    "+" => [0x92, 0xa0],
                    "-" => [0x93, 0xa1],
                    "*" => [0x94, 0xa2],
                    "/" => [0x95, 0xa3],
                    _ => unreachable!(),
                };
                out.push(ops[usize::from(a.ty == Some(Type::F64))]);
            }
            Kind::Binary(op, a, b)
                if self.checked
                    && (matches!(op.as_str(), "+" | "-" | "*")
                        || (op == "/" && matches!(t, Type::I8 | Type::I16))) =>
            {
                self.arithmetic(out, op, a, b);
            }
            Kind::Binary(op, a, b) => {
                self.emit(out, a);
                if matches!(op.as_str(), "&&" | "||") {
                    out.extend([0x04, 0x7f]);
                    if op == "&&" {
                        self.emit(out, b);
                    } else {
                        constant(out, false, 1);
                    }
                    out.push(0x05);
                    if op == "||" {
                        self.emit(out, b);
                    } else {
                        constant(out, false, 0);
                    }
                    out.push(0x0b);
                } else {
                    self.emit(out, b);
                    let ops = match op.as_str() {
                        "==" => [0x46, 0x51],
                        "!=" => [0x47, 0x52],
                        "<" => [0x49, 0x54],
                        ">" => [0x4b, 0x56],
                        "<=" => [0x4d, 0x58],
                        ">=" => [0x4f, 0x5a],
                        "+" => [0x6a, 0x7c],
                        "-" => [0x6b, 0x7d],
                        "*" => [0x6c, 0x7e],
                        "/" => [0x6e, 0x80],
                        "%" => [0x70, 0x82],
                        _ => unreachable!(),
                    };
                    let input = a.ty.unwrap();
                    let signed_op = input.is_signed()
                        && matches!(op.as_str(), "<" | ">" | "<=" | ">=" | "/" | "%");
                    out.push(ops[usize::from(ty(input) == 0x7e)] - u8::from(signed_op));
                }
            }
        }
    }
}

fn extend(out: &mut Vec<u8>, t: Type) {
    if ty(t) == 0x7f {
        out.push(if t.is_signed() { 0xac } else { 0xad });
    }
}

fn trap_if(out: &mut Vec<u8>) {
    out.extend([0x04, 0x40, 0x00, 0x0b]);
}

fn check(out: &mut Vec<u8>, index: usize, wide: bool, t: Option<Type>) {
    let (min, max) = match t {
        None => (0, 0),
        Some(Type::Bool) => (0, 1),
        Some(Type::I64 | Type::U64 | Type::F32 | Type::F64) => return,
        Some(Type::I32 | Type::U32) if !wide => return,
        Some(t) => (
            t.minimum().to_i64().unwrap(),
            t.maximum().unwrap().to_i64().unwrap(),
        ),
    };
    local(out, index);
    if min != 0 {
        constant(out, wide, min as u64);
        out.push(if wide { 0x7d } else { 0x6b });
    }
    constant(out, wide, (max - min) as u64);
    out.extend([if wide { 0x56 } else { 0x4b }, 0x04, 0x40, 0x00, 0x0b]);
}

pub fn emit(p: &Program) -> Result<Vec<u8>, String> {
    module(p, false)
}

pub fn emit_runtime(p: &Program) -> Result<Vec<u8>, String> {
    module(p, true)
}

#[test]
fn web_modules_trap_even_when_a_stalled_signed_step_would_return() {
    let mut program =
        gilt::syntax::parse(include_str!("../tests/fixtures/stalled_signed_step.gilt")).unwrap();
    gilt::engine::validate(&mut program).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    std::fs::write(dir.join("step.wasm"), emit(&program).unwrap()).unwrap();
    std::fs::write(dir.join("step.mjs"), gilt::web::emit(&program).unwrap()).unwrap();
    let host = r#"
        import assert from 'node:assert/strict';
        import {readFileSync} from 'node:fs';
        import {step} from './step.mjs';
        const {instance} = await WebAssembly.instantiate(readFileSync('step.wasm'));
        assert.equal(step(false, 65535, -42n), -42n);
        assert.throws(() => step(true, 65535, -42n), {name: 'RangeError', message: 'decreases'});
        assert.equal(instance.exports.step(0, 65535, -42n), -42n);
        assert.throws(() => instance.exports.step(1, 65535, -42n), WebAssembly.RuntimeError);
    "#;
    let run = std::process::Command::new("node")
        .current_dir(dir)
        .args(["--input-type=module", "-e", host])
        .output()
        .unwrap();
    assert!(run.status.success(), "{run:?}");
}

#[test]
fn checked_integer_operations_trap_before_a_result_can_wrap() {
    let mut program = gilt::syntax::parse(
        "fn product(a:u32,b:u32)->u32 { a * b }
         fn small(a:i8)->i8 { a / -1 }
         fn negate(a:i64)->i64 { -a }
         fn mul(a:i64,b:i64)->i64 { a * b }
         fn add(a:i64,b:i64)->i64 { a + b }
         fn sub(a:i64,b:i64)->i64 { a - b }
         fn narrow(a:u64)->i8 { convert<i8>(a) }
         fn widen(a:i32)->u64 { convert<u64>(a) }
         fn cast(a:i64)->i16 { convert<i16>(a) }",
    )
    .unwrap();
    gilt::engine::typecheck(&mut program).unwrap();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("checked.wasm"),
        emit_runtime(&program).unwrap(),
    )
    .unwrap();
    let host = r#"
const a = require('node:assert/strict');
const bytes = require('node:fs').readFileSync('checked.wasm');
const p = new WebAssembly.Instance(new WebAssembly.Module(bytes)).exports;
const min = -(1n << 63n), max = -min - 1n;
for (const x of [min, min+1n, -1n, 0n, 1n, 2n, max]) {
    for (const y of [min, -2n, -1n, 0n, 1n, 2n, max]) {
        for (const [fn, expected] of [[p.add,x+y], [p.sub,x-y], [p.mul,x*y]]) {
            if (expected < min || expected > max) a.throws(() => fn(x,y), WebAssembly.RuntimeError);
            else a.equal(fn(x,y), expected);
        }
    }
}
a.equal(p.product(65535,65537) >>> 0, 4294967295);
a.equal(p.cast(-32768n), -32768);
a.equal(p.narrow(127n), 127);
for (const run of [() => p.product(4294967295,4294967295), () => p.small(-128),
                   () => p.negate(min), () => p.narrow(-1n), () => p.narrow(128n),
                   () => p.widen(-1), () => p.cast(-32769n)]) {
    a.throws(run, WebAssembly.RuntimeError);
}
"#;
    assert!(
        std::process::Command::new("node")
            .current_dir(dir.path())
            .args(["-e", host])
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn wasm_exports_reject_readings_with_preconditions() {
    let mut program =
        gilt::syntax::parse("fn read(x: f32) -> f32 requires x.is_finite; { x }").unwrap();
    gilt::engine::typecheck(&mut program).unwrap();
    for export in [emit, emit_runtime] {
        assert!(export(&program).unwrap_err().contains("preconditions"));
    }
}

#[test]
#[ignore = "requires Node and GCC"]
fn guarded_and_unchecked_readings_obey_byte_limits() {
    let source = concat!(
        include_str!("../tests/fixtures/guarded_readings.gilt"),
        "fn raw32(x: f32) -> u8 { convert<u8>(x) }
         fn raw64(x: f64) -> i8 { convert<i8>(x) }
         fn raw_signed32(x: f32) -> i8 { convert<i8>(x) }
         fn raw_unsigned64(x: f64) -> u8 { convert<u8>(x) }"
    );
    let mut program = gilt::syntax::parse(source).unwrap();
    gilt::engine::validate(&mut program).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let c = dir.join("program.c");
    std::fs::write(&c, gilt::native::emit(&program).unwrap()).unwrap();
    gilt::native::compile(&c, &dir.join("program"), &dir.join("log")).unwrap();
    std::fs::write(
        dir.join("program.mjs"),
        gilt::web::emit_runtime(&program).unwrap(),
    )
    .unwrap();
    std::fs::write(dir.join("program.wasm"), emit_runtime(&program).unwrap()).unwrap();
    let run = std::process::Command::new("node")
        .current_dir(dir)
        .args([
            "--input-type=module",
            "-e",
            include_str!("../tests/fixtures/guarded_readings.mjs"),
            "cross-target",
        ])
        .output()
        .unwrap();
    assert!(run.status.success(), "{run:?}");
}

#[test]
fn wasm_exports_reject_float_conversions_in_integer_functions() {
    for ty in ["f32", "f64"] {
        let source = format!("fn round(x: u8) -> u8 {{ convert<u8>(convert<{ty}>(x)) }}");
        let mut program = gilt::syntax::parse(&source).unwrap();
        gilt::engine::typecheck(&mut program).unwrap();
        for export in [emit, emit_runtime] {
            assert!(export(&program).unwrap_err().contains(ty));
        }
    }
}

fn module(p: &Program, checked: bool) -> Result<Vec<u8>, String> {
    values::validate(p)?;
    let mut module = b"\0asm\x01\0\0\0".to_vec();
    let mut sections: [Vec<u8>; 4] = Default::default();
    let [types, functions, exports, code] = &mut sections;
    let mut blocks = Vec::new();
    let mut literals = Vec::new();
    let strings = p.first_string.is_some();
    let n = p.functions.len();
    let count = if strings {
        2 * n + strings::HELPERS.len()
    } else {
        n
    };
    uint(functions, count);
    uint(code, count);
    uint(exports, if strings { n + 2 } else { n });
    for (i, f) in p.functions.iter().enumerate() {
        if !f.requires.is_empty() {
            return Err(format!(
                "wasm requires total functions: `{}` has preconditions",
                f.name
            ));
        }
        types.push(0x60);
        let inputs = f
            .params
            .iter()
            .flat_map(|(_, t)| layout(p, *t))
            .collect::<Vec<_>>();
        let params = inputs.len();
        if params > 1000 {
            return Err(format!(
                "Wasm export `{}` exceeds 1000 parameter slots",
                f.name
            ));
        }
        blob(types, &inputs);
        blob(types, &layout(p, f.returns));
        uint(functions, i);
        blob(exports, f.name.as_bytes());
        exports.push(0);
        uint(
            exports,
            if strings {
                n + strings::HELPERS.len() + i
            } else {
                i
            },
        );
        let mut body = Vec::new();
        let mut ctx = Code {
            program: p,
            checked,
            blocks: &mut blocks,
            params,
            bindings: BTreeMap::new(),
            locals: Vec::new(),
            literals: &mut literals,
        };
        let mut j = 0;
        for (name, t) in &f.params {
            ctx.bindings.insert(name.clone(), j);
            if *t != Type::String {
                values::validate_input(p, &mut body, j, *t);
            }
            j += layout(p, *t).len();
        }
        if let Some(t) = gilt::engine::tail(f) {
            body.extend([0x03, ty(f.returns)]);
            ctx.emit(&mut body, t.guard);
            if !t.when {
                body.push(0x45);
            }
            body.extend([0x04, 0x40]);
            let saved = params + ctx.locals.len();
            let rank_type = ty(f.params[t.measure].1);
            ctx.locals.push(rank_type);
            local(&mut body, t.measure);
            body.push(0x21);
            uint(&mut body, saved);
            for arg in t.args {
                ctx.emit(&mut body, arg);
            }
            for j in (0..params).rev() {
                body.push(0x21);
                uint(&mut body, j);
            }
            local(&mut body, t.measure);
            local(&mut body, saved);
            body.push(if rank_type == 0x7e { 0x5a } else { 0x4f });
            body.extend([0x04, 0x40, 0x00, 0x0b, 0x0c, 1, 0x0b]);
            ctx.emit(&mut body, t.base);
            body.push(0x0b);
        } else {
            ctx.emit(&mut body, &f.body);
        }
        body.push(0x0b);
        let mut function = Vec::new();
        uint(&mut function, ctx.locals.len());
        for t in ctx.locals {
            function.extend([1, t]);
        }
        function.extend(body);
        blob(code, &function);
    }
    let mut signatures = Vec::new();
    let helper_type = n + blocks.len();
    uint(
        &mut signatures,
        helper_type + if strings { strings::HELPERS.len() } else { 0 },
    );
    signatures.append(types);
    for slots in blocks {
        signatures.extend([0x60, 0]);
        blob(&mut signatures, &slots);
    }
    *types = signatures;
    if strings {
        strings::append(p, helper_type, &mut sections);
    }
    for (id, section) in [1, 3, 7, 10].into_iter().zip(sections) {
        if strings && id == 7 {
            strings::memory(&mut module, literals.len())?;
        }
        module.push(id);
        blob(&mut module, &section);
    }
    if !literals.is_empty() {
        strings::data(&mut module, &literals);
    }
    Ok(module)
}
