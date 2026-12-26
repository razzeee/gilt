use gilt::syntax::{Expr, Function, Kind, Program, Type};
use num_traits::ToPrimitive;

fn uint(bytes: &mut Vec<u8>, mut n: usize) {
    while n >= 128 {
        bytes.push(n as u8 | 128);
        n >>= 7;
    }
    bytes.push(n as u8);
}

fn constant(bytes: &mut Vec<u8>, wide: bool, value: u64) {
    bytes.push(if wide { 0x42 } else { 0x41 });
    let mut n = value as i64;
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
    }
}

fn expression(out: &mut Vec<u8>, e: &Expr, f: &Function, p: &Program) {
    let emit = |out: &mut Vec<u8>, child| expression(out, child, f, p);
    match &e.kind {
        Kind::Number(n) => constant(out, e.ty == Some(Type::U64), n.to_u64().unwrap()),
        Kind::Bool(b) => constant(out, false, u64::from(*b)),
        Kind::Name(name) => {
            out.push(0x20);
            uint(out, f.params.iter().position(|(n, _)| n == name).unwrap());
        }
        Kind::Call(name, args) => {
            for a in args {
                emit(out, a);
            }
            out.push(0x10);
            uint(
                out,
                p.functions.iter().position(|g| g.name == *name).unwrap(),
            );
        }
        Kind::If(c, a, b) => {
            emit(out, c);
            out.extend([0x04, ty(e.ty.unwrap())]);
            emit(out, a);
            out.push(0x05);
            emit(out, b);
            out.push(0x0b);
        }
        Kind::Not(a) => {
            emit(out, a);
            out.push(0x45);
        }
        Kind::Binary(op, a, b) => {
            emit(out, a);
            if matches!(op.as_str(), "&&" | "||") {
                out.extend([0x04, 0x7f]);
                if op == "&&" {
                    emit(out, b);
                } else {
                    constant(out, false, 1);
                }
                out.push(0x05);
                if op == "||" {
                    emit(out, b);
                } else {
                    constant(out, false, 0);
                }
                out.push(0x0b);
            } else {
                emit(out, b);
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

pub fn emit(p: &Program) -> Result<Vec<u8>, String> {
    let mut module = b"\0asm\x01\0\0\0".to_vec();
    let mut sections: [Vec<u8>; 4] = Default::default();
    for section in &mut sections {
        uint(section, p.functions.len());
    }
    let [types, functions, exports, code] = &mut sections;
    for (i, f) in p.functions.iter().enumerate() {
        if !f.requires.is_empty() {
            return Err(format!(
                "wasm requires total functions: `{}` has preconditions",
                f.name
            ));
        }
        types.push(0x60);
        uint(types, f.params.len());
        types.extend(f.params.iter().map(|(_, t)| ty(*t)));
        types.extend([1, ty(f.returns)]);
        uint(functions, i);
        blob(exports, f.name.as_bytes());
        exports.push(0);
        uint(exports, i);
        let mut body = vec![0];
        for (j, (_, t)) in f.params.iter().enumerate() {
            if *t != Type::U64 {
                body.push(0x20);
                uint(&mut body, j);
                constant(&mut body, false, if *t == Type::Bool { 1 } else { 255 });
                body.extend([0x4b, 0x04, 0x40, 0x00, 0x0b]);
            }
        }
        expression(&mut body, &f.body, f, p);
        body.push(0x0b);
        blob(code, &body);
    }
    for (id, section) in [1, 3, 7, 10].into_iter().zip(sections) {
        module.push(id);
        blob(&mut module, &section);
    }
    Ok(module)
}
