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
    let entry = checked_entry(program, function, header)?;
    let store = match entry.constant {
        None => [0x40, 0x88, 0x3e],
        Some(n) => [0xc6, 0x06, n],
    };
    let object = elf(&entry.symbol, store, entry.statuses);
    Ok((entry.symbol, object))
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
    let mut statuses = [INVALID_ARGUMENT; 256];
    for input in 0..=u8::MAX {
        let value = match ty {
            Type::Bool if input > 1 => continue,
            Type::Bool => Value::Bool(input == 1),
            _ => Value::Number(input.into()),
        };
        let env = Env::from([(argument.clone(), value)]);
        let admitted = engine::admitted(function, &env, program).map_err(|d| {
            format!(
                "{}({input}) at bytes {}..{}: {}",
                function.name, d.start, d.end, d.message
            )
        })?;
        statuses[input as usize] = if admitted { OK } else { PRECONDITION_FAILED };
    }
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

fn elf(symbol: &str, store: [u8; 3], statuses: [u8; 256]) -> Vec<u8> {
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

    let mut strings = vec![0];
    let mut intern = |s: &str| {
        let index = strings.len() as u32;
        strings.extend(s.as_bytes());
        strings.push(0);
        index
    };
    let text_name = intern(".text");
    let symbols_name = intern(".symtab");
    let strings_name = intern(".strtab");
    let stack_name = intern(".note.GNU-stack");
    let export = intern(symbol);

    let mut bytes = vec![0; 64];
    bytes[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    bytes[16..18].copy_from_slice(&1u16.to_le_bytes());
    bytes[18..20].copy_from_slice(&62u16.to_le_bytes());
    bytes[20..24].copy_from_slice(&1u32.to_le_bytes());
    bytes[52..54].copy_from_slice(&64u16.to_le_bytes());
    bytes[58..60].copy_from_slice(&64u16.to_le_bytes());
    bytes[60..62].copy_from_slice(&5u16.to_le_bytes());
    bytes[62..64].copy_from_slice(&3u16.to_le_bytes());

    let text_offset = bytes.len() as u64;
    bytes.extend(&text);
    bytes.resize(bytes.len().next_multiple_of(8), 0);
    let symbols_offset = bytes.len() as u64;
    bytes.extend([0; 24]);
    bytes.extend(export.to_le_bytes());
    bytes.extend([0x12, 0, 1, 0]);
    bytes.extend(0u64.to_le_bytes());
    bytes.extend(code_size.to_le_bytes());
    let strings_offset = bytes.len() as u64;
    bytes.extend(&strings);
    bytes.resize(bytes.len().next_multiple_of(8), 0);
    let sections = bytes.len() as u64;
    bytes[40..48].copy_from_slice(&sections.to_le_bytes());
    bytes.extend([0; 64]);
    for (name, kind, flags, offset, size, link, info, align, stride) in [
        (
            text_name,
            1u32,
            6u64,
            text_offset,
            text.len() as u64,
            0u32,
            0u32,
            1u64,
            0u64,
        ),
        (symbols_name, 2, 0, symbols_offset, 48, 3, 1, 8, 24),
        (
            strings_name,
            3,
            0,
            strings_offset,
            strings.len() as u64,
            0,
            0,
            1,
            0,
        ),
        (stack_name, 1, 0, sections, 0, 0, 0, 1, 0),
    ] {
        bytes.extend(name.to_le_bytes());
        bytes.extend(kind.to_le_bytes());
        bytes.extend(flags.to_le_bytes());
        bytes.extend(0u64.to_le_bytes());
        bytes.extend(offset.to_le_bytes());
        bytes.extend(size.to_le_bytes());
        bytes.extend(link.to_le_bytes());
        bytes.extend(info.to_le_bytes());
        bytes.extend(align.to_le_bytes());
        bytes.extend(stride.to_le_bytes());
    }
    bytes
}
