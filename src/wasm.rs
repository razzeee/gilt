use gilt::syntax::{Expr, Kind, Program, Type};
use num_traits::ToPrimitive;
use std::collections::BTreeMap;

fn uint(bytes: &mut Vec<u8>, mut n: usize) {
    while n >= 128 {
        bytes.push(n as u8 | 128);
        n >>= 7;
    }
    bytes.push(n as u8);
}

fn constant(bytes: &mut Vec<u8>, wide: bool, value: u64) {
    bytes.push(if wide { 0x42 } else { 0x41 });
    signed(bytes, value as i64);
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
        Type::U64 => 0x7e,
        Type::U8 | Type::Bool => 0x7f,
        Type::Int => unreachable!(),
        _ => {
            if t.cases()
                .unwrap()
                .iter()
                .any(|(_, v)| *v == Some(Type::U64))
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
    bindings: BTreeMap<String, usize>,
    params: usize,
    locals: Vec<u8>,
}

impl Code<'_> {
    fn branch(&self, out: &mut Vec<u8>, t: Type) {
        out.push(0x04);
        if t.cases().is_some() {
            signed(
                out,
                (self.program.functions.len() + usize::from(ty(t) == 0x7e)) as i64,
            );
        } else {
            out.push(ty(t));
        }
    }
    fn emit(&mut self, out: &mut Vec<u8>, e: &Expr) {
        let t = e.ty.unwrap();
        match &e.kind {
            Kind::Record(_) | Kind::Field(..) => {
                unreachable!("records have no Wasm representation")
            }
            Kind::Number(n) => constant(out, e.ty == Some(Type::U64), n.to_u64().unwrap()),
            Kind::Bool(b) => constant(out, false, u64::from(*b)),
            Kind::Name(name) => {
                let i = self.bindings[name];
                local(out, i);
                if t.cases().is_some() {
                    local(out, i + 1);
                }
            }
            Kind::Construct(case, payload) => {
                constant(out, false, case.tag() as u64);
                if let Some(value) = payload {
                    self.emit(out, value);
                    if ty(t) == 0x7e && value.ty != Some(Type::U64) {
                        out.push(0xad);
                    }
                } else {
                    constant(out, ty(t) == 0x7e, 0);
                }
            }
            Kind::Match(input, arms) => {
                self.emit(out, input);
                let union = input.ty.unwrap();
                let slot = self.params + self.locals.len();
                self.locals.push(ty(union));
                out.push(0x21);
                uint(out, slot);
                out.push(0x45);
                self.branch(out, t);
                for (i, arm) in arms.iter().enumerate() {
                    if i == 1 {
                        out.push(0x05);
                    }
                    if let Some(name) = &arm.binding {
                        let mut index = slot;
                        if ty(union) == 0x7e && union.cases().unwrap()[i].1 != Some(Type::U64) {
                            index = self.params + self.locals.len();
                            self.locals.push(0x7f);
                            local(out, slot);
                            out.extend([0xa7, 0x21]);
                            uint(out, index);
                        }
                        self.bindings.insert(name.clone(), index);
                    }
                    self.emit(out, &arm.body);
                    if let Some(name) = &arm.binding {
                        self.bindings.remove(name);
                    }
                }
                out.push(0x0b);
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
            Kind::Not(a) => {
                self.emit(out, a);
                out.push(0x45);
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
                    out.push(ops[usize::from(a.ty == Some(Type::U64))]);
                }
            }
        }
    }
}

fn check(out: &mut Vec<u8>, index: usize, wide: bool, t: Option<Type>) {
    let max = match t {
        None => 0,
        Some(Type::Bool) => 1,
        Some(Type::U8) => 255,
        Some(Type::U64) => return,
        _ => unreachable!(),
    };
    local(out, index);
    constant(out, wide, max);
    out.extend([if wide { 0x56 } else { 0x4b }, 0x04, 0x40, 0x00, 0x0b]);
}

pub fn emit(p: &Program) -> Result<Vec<u8>, String> {
    p.require_builtin_types("Wasm export")
        .map_err(|d| d.message)?;
    let mut module = b"\0asm\x01\0\0\0".to_vec();
    let mut sections: [Vec<u8>; 4] = Default::default();
    let [types, functions, exports, code] = &mut sections;
    let unions = p
        .functions
        .iter()
        .any(|f| f.returns.cases().is_some() || f.params.iter().any(|(_, t)| t.cases().is_some()));
    uint(types, p.functions.len() + if unions { 2 } else { 0 });
    for section in [&mut *functions, &mut *exports, &mut *code] {
        uint(section, p.functions.len());
    }
    for (i, f) in p.functions.iter().enumerate() {
        if !f.requires.is_empty() {
            return Err(format!(
                "wasm requires total functions: `{}` has preconditions",
                f.name
            ));
        }
        types.push(0x60);
        let params = f.params.len() + f.params.iter().filter(|(_, t)| t.cases().is_some()).count();
        uint(types, params);
        for (_, t) in &f.params {
            if t.cases().is_some() {
                types.push(0x7f);
            }
            types.push(ty(*t));
        }
        if f.returns.cases().is_some() {
            types.extend([2, 0x7f, ty(f.returns)]);
        } else {
            types.extend([1, ty(f.returns)]);
        }
        uint(functions, i);
        blob(exports, f.name.as_bytes());
        exports.push(0);
        uint(exports, i);
        let mut body = Vec::new();
        let mut ctx = Code {
            program: p,
            params,
            bindings: BTreeMap::new(),
            locals: Vec::new(),
        };
        let mut j = 0;
        for (name, t) in &f.params {
            ctx.bindings.insert(name.clone(), j);
            if let Some([(_, a), (_, b)]) = t.cases() {
                check(&mut body, j, false, Some(Type::Bool));
                local(&mut body, j);
                body.extend([0x04, 0x40]);
                j += 1;
                check(&mut body, j, ty(*t) == 0x7e, b);
                body.push(0x05);
                check(&mut body, j, ty(*t) == 0x7e, a);
                body.push(0x0b);
            } else {
                check(&mut body, j, false, Some(*t));
            }
            j += 1;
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
    if unions {
        for payload in [0x7f, 0x7e] {
            types.extend([0x60, 0, 2, 0x7f, payload]);
        }
    }
    for (id, section) in [1, 3, 7, 10].into_iter().zip(sections) {
        module.push(id);
        blob(&mut module, &section);
    }
    Ok(module)
}
