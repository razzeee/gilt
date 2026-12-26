use super::elf;
use gilt::{
    engine::{self, Env, Value},
    ir::{ByteFunction, ByteOp},
    profile,
    syntax::{Function, Kind, Program, Type},
};
use std::{fs, path::Path};

const OK: u8 = 0;
pub(super) const INVALID_ARGUMENT: u8 = 1;
const PRECONDITION_FAILED: u8 = 2;

pub(super) fn build(
    program: &Program,
    dir: &Path,
) -> Result<[serde_json::Value; 2], Box<dyn std::error::Error>> {
    let [function] = program.functions.as_slice() else {
        return Err("direct object requires exactly one function".into());
    };
    let mut header = String::new();
    let (_, object) = emit(program, function, &mut header)?;
    write(dir, "program.o", object, header)
}

pub(super) fn emit(
    program: &Program,
    function: &Function,
    header: &mut String,
) -> Result<(String, Vec<u8>), Box<dyn std::error::Error>> {
    let export = lower(program, function, header)?;
    let object = elf::object(62, &export);
    Ok((export.symbol, object))
}

pub(super) fn sharedlib(
    program: &Program,
    dir: &Path,
) -> Result<[serde_json::Value; 2], Box<dyn std::error::Error>> {
    if program.functions.is_empty() {
        return Err("direct sharedlib requires at least one function".into());
    }
    let mut header = String::from("uint32_t gilt_abi_version(void);\n");
    let mut exports = vec![elf::Export {
        symbol: "gilt_abi_version".into(),
        text: vec![0xb8, 1, 0, 0, 0, 0xc3],
        code_size: 6,
    }];
    for function in &program.functions {
        exports.push(lower(program, function, &mut header)?);
    }
    write(dir, "libprogram.so", elf::shared(62, &exports), header)
}

fn lower(
    program: &Program,
    function: &Function,
    header: &mut String,
) -> Result<elf::Export, Box<dyn std::error::Error>> {
    let entry = checked_entry(program, function, header)?;
    let store = match entry.constant {
        None => [0x40, 0x88, 0x3e],
        Some(n) => [0xc6, 0x06, n],
    };
    Ok(code(entry.symbol, store, entry.statuses))
}

pub(super) struct CheckedEntry {
    pub symbol: String,
    pub constant: Option<u8>,
    pub statuses: [u8; 256],
}

pub(super) fn checked_entry(
    program: &Program,
    function: &Function,
    header: &mut String,
) -> Result<CheckedEntry, Box<dyn std::error::Error>> {
    let [(argument, ty @ (Type::U8 | Type::Bool))] = function.params.as_slice() else {
        return Err("C ABI requires one u8 or bool argument".into());
    };
    let body = &function.body;
    let op = match (ty, function.returns, &body.kind) {
        (Type::Bool, Type::Bool, Kind::Name(name)) if name == argument => Some(ByteOp::Argument),
        (Type::Bool, Type::Bool, Kind::Bool(b)) => Some(ByteOp::Constant(u8::from(*b))),
        _ => ByteFunction::lower(function).map(|entry| entry.body.op),
    };
    let constant = match op {
        Some(ByteOp::Argument) => None,
        Some(ByteOp::Constant(n)) => Some(n),
        _ => {
            return Err(format!(
                "C ABI: expected argument or literal of the same type in {} at bytes {}..{}",
                function.name, body.start, body.end
            )
            .into());
        }
    };
    let statuses = statuses(program, function, argument, *ty)?;
    let symbol = format!("gilt_v1_{}", function.name);
    header.push_str(&format!(
        "int32_t {symbol}(uint8_t input, uint8_t *output);\n"
    ));
    Ok(CheckedEntry {
        symbol,
        constant,
        statuses,
    })
}

pub(super) fn statuses(
    program: &Program,
    function: &Function,
    argument: &str,
    ty: Type,
) -> Result<[u8; 256], String> {
    let mut statuses = [INVALID_ARGUMENT; 256];
    for input in 0..=u8::MAX {
        let value = match ty {
            Type::Bool if input > 1 => continue,
            Type::Bool => Value::Bool(input == 1),
            _ => Value::Number(input.into()),
        };
        let env = Env::from([(argument.to_owned(), value)]);
        let admitted = engine::admitted(function, &env, program).map_err(|d| {
            format!(
                "{}({input}) at bytes {}..{}: {}",
                function.name, d.start, d.end, d.message
            )
        })?;
        statuses[input as usize] = if admitted { OK } else { PRECONDITION_FAILED };
    }
    Ok(statuses)
}

pub(super) fn write(
    dir: &Path,
    path: &str,
    object: Vec<u8>,
    header: String,
) -> Result<[serde_json::Value; 2], Box<dyn std::error::Error>> {
    profile::count("native.binary_bytes", object.len());
    fs::write(dir.join(path), object)?;
    write_header(dir, header)?;
    let artifact = |path| {
        super::evidence::artifact(dir, path, "native", "direct", "x86_64-linux-sysv-gilt-v1")
    };
    Ok([artifact(path)?, artifact("program.h")?])
}

pub(super) fn write_header(dir: &Path, header: String) -> std::io::Result<()> {
    fs::write(
        dir.join("program.h"),
        format!(
            "#include <stdint.h>
#define GILT_V1_OK {OK}
#define GILT_V1_INVALID_ARGUMENT {INVALID_ARGUMENT}
#define GILT_V1_PRECONDITION_FAILED {PRECONDITION_FAILED}
{header}"
        ),
    )
}

fn code(symbol: String, store: [u8; 3], statuses: [u8; 256]) -> elf::Export {
    let mut text = vec![
        0xb8,
        INVALID_ARGUMENT,
        0,
        0,
        0,
        0x48,
        0x85,
        0xf6,
        0x75,
        1,
        0xc3,
    ];
    text.extend([0x40, 0x0f, 0xb6, 0xff]);
    text.extend([0x48, 0x8d, 0x05, 12, 0, 0, 0]);
    text.extend([0x0f, 0xb6, 0x04, 0x38, 0x85, 0xc0, 0x75, 3]);
    text.extend(store);
    text.push(0xc3);
    let code_size = text.len() as u64;
    text.extend(statuses);
    elf::Export {
        symbol,
        text,
        code_size,
    }
}
