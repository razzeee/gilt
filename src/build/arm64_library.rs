use super::{elf, evidence, object};
use gilt::{
    profile,
    syntax::{Function, Kind, Program, Type},
};
use std::{fs, path::Path};

const RET: u32 = 0xd65f03c0;
const AARCH64: u16 = 183;

pub(super) fn build(
    program: &Program,
    dir: &Path,
    multiple: bool,
    kind: &str,
) -> Result<[serde_json::Value; 2], Box<dyn std::error::Error>> {
    let mut header = String::new();
    let (name, bytes) = match (kind, program.functions.as_slice()) {
        ("object", [function]) => {
            let export = emit(program, function, &mut header)?;
            ("program.o", elf::object(AARCH64, &export))
        }
        ("object", _) => return Err("linux-arm64 object requires exactly one function".into()),
        ("sharedlib", []) => {
            return Err("linux-arm64 sharedlib requires at least one function".into());
        }
        ("sharedlib", functions) => {
            header.push_str("uint32_t gilt_abi_version(void);\n");
            let mut exports = vec![elf::Export {
                symbol: "gilt_abi_version".into(),
                text: [0x52800020, RET]
                    .into_iter()
                    .flat_map(u32::to_le_bytes)
                    .collect(),
                code_size: 8,
            }];
            for function in functions {
                exports.push(emit(program, function, &mut header)?);
            }
            ("libprogram.so", elf::shared(AARCH64, &exports))
        }
        _ => return Err(format!("unsupported linux-arm64 library kind: {kind}").into()),
    };
    let prefix = if multiple {
        fs::create_dir(dir.join("linux-arm64"))?;
        "linux-arm64/"
    } else {
        ""
    };
    let path = format!("{prefix}{name}");
    let declarations = format!("{prefix}program.h");
    profile::count("native.binary_bytes", bytes.len());
    fs::write(dir.join(&path), bytes)?;
    fs::write(dir.join(&declarations), object::declarations(&header))?;
    let artifact = |path| {
        evidence::artifact(
            dir,
            path,
            "linux-arm64",
            "direct",
            "aarch64-linux-aapcs64-gilt-v1",
        )
    };
    Ok([artifact(&path)?, artifact(&declarations)?])
}

fn emit(
    program: &Program,
    function: &Function,
    header: &mut String,
) -> Result<elf::Export, String> {
    let [(argument, ty @ (Type::U8 | Type::Bool | Type::U64))] = function.params.as_slice() else {
        return Err("linux-arm64 library requires one u8, bool or u64 argument".into());
    };
    let body = &function.body;
    let literal = match &body.kind {
        Kind::Name(name) if name == argument => None,
        Kind::Bool(value) => Some(u64::from(*value)),
        Kind::Number(n) => Some(u64::try_from(n).map_err(|e| e.to_string())?),
        _ => {
            return Err(format!(
                "linux-arm64 library: expected argument or literal in {} at bytes {}..{}",
                function.name, body.start, body.end
            ));
        }
    };
    if *ty != function.returns {
        return Err("linux-arm64 library requires matching input and output types".into());
    }
    let symbol = format!("gilt_v1_{}", function.name);
    let ctype = if *ty == Type::U64 {
        "uint64_t"
    } else {
        "uint8_t"
    };
    header.push_str(&format!(
        "int32_t {symbol}({ctype} input, {ctype} *output);\n"
    ));
    let mut code = vec![0xb5000061, 0x52800020, RET];
    let mut table = None;
    if *ty == Type::U64 {
        for condition in &function.requires {
            if !matches!(&condition.kind, Kind::Binary(op, left, right)
                if op == ">" && matches!(&left.kind, Kind::Name(n) if n == argument)
                && matches!(&right.kind, Kind::Number(n) if n == &0.into()))
            {
                return Err(format!(
                    "linux-arm64 library supports only requires {argument} > 0 for u64 at bytes {}..{}",
                    condition.start, condition.end
                ));
            }
            code.extend([0xb5000060, 0x52800040, RET]);
        }
        if let Some(value) = literal {
            for i in 0..4 {
                let part = ((value >> (16 * i)) & 0xffff) as u32;
                let mov = if i == 0 { 0xd2800000 } else { 0xf2800000 };
                code.push(mov | (i << 21) | (part << 5));
            }
        }
        code.extend([0xf9000020, 0x52800000, RET]);
    } else {
        table = Some(object::statuses(program, function, argument, *ty)?);
        code.extend([
            0x12001c02,
            0x100000c3,
            0x38626860,
            0x35000060,
            literal.map_or(0xd503201f, |n| 0x52800002 | ((n as u32) << 5)),
            0x39000022,
            RET,
        ]);
    }
    let size = code.len() as u64 * 4;
    let mut text: Vec<_> = code.into_iter().flat_map(u32::to_le_bytes).collect();
    if let Some(table) = table {
        text.extend(table);
    }
    Ok(elf::Export {
        symbol,
        text,
        code_size: size,
    })
}
