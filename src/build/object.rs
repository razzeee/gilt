use gilt::{
    ir::{ByteFunction, ByteOp},
    profile,
    syntax::{Function, Program},
};
use std::{fs, path::Path};

pub(super) fn build(
    program: &Program,
    dir: &Path,
) -> Result<[serde_json::Value; 2], Box<dyn std::error::Error>> {
    let [function] = program.functions.as_slice() else {
        return Err("direct object requires exactly one function".into());
    };
    let mut header = String::new();
    let (_, object) = emit(function, &mut header)?;
    write(dir, "program.o", object, header)
}

pub(super) fn emit(
    function: &Function,
    header: &mut String,
) -> Result<(String, Vec<u8>), Box<dyn std::error::Error>> {
    let entry = ByteFunction::lower(function)
        .filter(|_| function.requires.is_empty())
        .ok_or("direct object requires a unary u8 -> u8 function without requires")?;
    let store = match entry.body.op {
        ByteOp::Argument => [0x40, 0x88, 0x3e],
        ByteOp::Constant(n) => [0xc6, 0x06, n],
        ByteOp::Checked(..) => {
            return Err(format!(
                "direct object: expected argument or byte literal in {} at bytes {}..{}",
                entry.name, entry.body.span.start, entry.body.span.end
            )
            .into());
        }
    };
    let symbol = format!("gilt_v1_{}", entry.name);
    header.push_str(&format!(
        "int32_t {symbol}(uint8_t input, uint8_t *output);\n"
    ));
    let object = elf(&symbol, store);
    Ok((symbol, object))
}

pub(super) fn write(
    dir: &Path,
    path: &str,
    object: Vec<u8>,
    header: String,
) -> Result<[serde_json::Value; 2], Box<dyn std::error::Error>> {
    profile::count("native.binary_bytes", object.len());
    fs::write(dir.join(path), object)?;
    fs::write(
        dir.join("program.h"),
        format!("#include <stdint.h>\n{header}"),
    )?;
    let artifact = |path| {
        super::evidence::artifact(dir, path, "native", "direct", "x86_64-linux-sysv-gilt-v1")
    };
    Ok([artifact(path)?, artifact("program.h")?])
}

fn elf(symbol: &str, store: [u8; 3]) -> Vec<u8> {
    let mut text = vec![0x48, 0x85, 0xf6, 0x74, 0x06];
    text.extend(store);
    text.extend([0x31, 0xc0, 0xc3, 0xb8, 1, 0, 0, 0, 0xc3]);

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
    bytes.extend((text.len() as u64).to_le_bytes());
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
