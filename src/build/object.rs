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
    if let [(argument, ty)] = function.params.as_slice()
        && let Some([(_, zero), (_, one)]) = ty.cases()
        && function.returns == *ty
        && matches!(&function.body.kind, Kind::Name(name) if name == argument)
        && function.requires.is_empty()
    {
        let symbol = format!("gilt_v1_{}", function.name);
        if !header.contains(TAGGED_HEADER) {
            header.push_str(TAGGED_HEADER);
        }
        header.push_str(&format!(
            "/** {ty} */\nint32_t {symbol}(gilt_tagged_v1 input, gilt_tagged_v1 *output);\n"
        ));
        return Ok(tagged_code(symbol, payload_range(zero), payload_range(one)));
    }
    if function.returns.cases().is_some()
        || function.params.iter().any(|(_, ty)| ty.cases().is_some())
    {
        return Err(format!(
            "C ABI: expected a tagged identity function with one argument and no requires in {} at bytes {}..{}",
            function.name, function.span.start, function.span.end
        ).into());
    }
    let entry = checked_entry(program, function, header)?;
    let store = match entry.constant {
        None => [0x40, 0x88, 0x3e],
        Some(n) => [0xc6, 0x06, n],
    };
    Ok(code(entry.symbol, store, entry.statuses))
}

pub(super) const TAGGED_HEADER: &str = "#ifndef GILT_V1_TAGGED_DEFINED
#define GILT_V1_TAGGED_DEFINED
#define GILT_V1_NONE 0
#define GILT_V1_SOME 1
#define GILT_V1_OK_TAG 0
#define GILT_V1_ERR 1
/** System V AMD64, 16 bytes aligned to 8. Offsets: tag 0, zero padding 1, payload 8.
 * Option uses None/Some and Result uses Ok/Err. None requires payload 0.
 * Use 0 or 1 for bool. Extend the selected integer to 64 bits with
 * sign extension for signed types and zero extension for unsigned types.
 * Pass input by value and caller-owned writable output. Invalid input or NULL
 * returns GILT_V1_INVALID_ARGUMENT without writing. Success writes the result
 * and returns GILT_V1_OK. The function never retains the pointer. */
typedef struct { uint8_t tag; uint8_t padding[7]; uint64_t payload; } gilt_tagged_v1;
#endif
";

pub(super) struct PayloadRange {
    pub bias: u64,
    pub limit: u64,
}

pub(super) fn payload_range(ty: Option<Type>) -> PayloadRange {
    let (bias, limit) = match ty {
        None => (0, 0),
        Some(Type::Bool) => (0, 1),
        Some(Type::U8) => (0, u8::MAX.into()),
        Some(Type::I8) => (1 << 7, u8::MAX.into()),
        Some(Type::U16) => (0, u16::MAX.into()),
        Some(Type::I16) => (1 << 15, u16::MAX.into()),
        Some(Type::U32) => (0, u32::MAX.into()),
        Some(Type::I32) => (1 << 31, u32::MAX.into()),
        Some(Type::U64 | Type::I64) => (0, u64::MAX),
        _ => unreachable!(),
    };
    PayloadRange { bias, limit }
}

fn tagged_code(symbol: String, zero: PayloadRange, one: PayloadRange) -> elf::Export {
    let mut text = vec![0xb8, INVALID_ARGUMENT, 0, 0, 0];
    text.extend([0x48, 0x85, 0xd2, 0x75, 1, 0xc3]);
    text.extend([0x48, 0x83, 0xff, 1, 0x76, 1, 0xc3]);
    text.extend([0x48, 0xb9]);
    text.extend(zero.limit.to_le_bytes());
    text.extend([0x49, 0xb8]);
    text.extend(one.limit.to_le_bytes());
    text.extend([0x49, 0x0f, 0x44, 0xc8]);
    text.extend([0x49, 0xb8]);
    text.extend(zero.bias.to_le_bytes());
    text.extend([0x49, 0xb9]);
    text.extend(one.bias.to_le_bytes());
    text.extend([0x4d, 0x0f, 0x44, 0xc1]);
    text.extend([0x49, 0x01, 0xf0, 0x49, 0x39, 0xc8, 0x76, 1, 0xc3]);
    text.extend([0x48, 0x89, 0x3a, 0x48, 0x89, 0x72, 8]);
    text.extend([0x31, 0xc0, 0xc3]);
    elf::Export {
        symbol,
        code_size: text.len() as u64,
        text,
    }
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
