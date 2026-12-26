use super::evidence;
use gilt::syntax::{Kind, Program, Type};
use std::{fs, path::Path};

pub(super) fn build(
    program: &Program,
    dir: &Path,
    multiple: bool,
    target: &str,
) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let [entry] = program.functions.as_slice() else {
        return Err(format!("{target} requires one entry function").into());
    };
    let [(name, ty)] = entry.params.as_slice() else {
        return Err(format!("{target} requires one argument").into());
    };
    if !entry.requires.is_empty() || !matches!(ty, Type::U8 | Type::U64) || entry.returns != *ty {
        return Err(format!("{target} requires u8 -> u8 or u64 -> u64 without requires").into());
    }
    let constant = match &entry.body.kind {
        Kind::Name(id) if id == name => None,
        Kind::Number(n) => Some(u64::try_from(n)?),
        _ => {
            return Err(format!(
                "{target}: expected the argument or a literal in {} at bytes {}..{}",
                entry.name, entry.body.start, entry.body.end
            )
            .into());
        }
    };
    let (image, abi) = if target == "windows-arm64" {
        let code = super::arm64::windows_console(*ty, constant, IAT - TEXT, FORMAT - TEXT)?;
        (pe(0xaa64, &code), "aarch64-windows")
    } else {
        (pe(0x8664, &console(*ty, constant)), "x86_64-windows")
    };
    gilt::profile::count("native.binary_bytes", image.len());
    let path = if multiple {
        fs::create_dir(dir.join(target))?;
        format!("{target}/program.exe")
    } else {
        "program.exe".to_string()
    };
    fs::write(dir.join(&path), image)?;
    Ok(evidence::artifact(dir, &path, target, "direct", abi)?)
}

const TEXT: u32 = 0x1000;
const IMPORTS: u32 = 0x2000;
const IAT: u32 = IMPORTS + 0x48;
const FORMAT: u32 = IMPORTS + 0xc0;

fn pe(machine: u16, code: &[u8]) -> Vec<u8> {
    let mut image = vec![0; 0x600];
    let mut write = |offset: usize, bytes: &[u8]| {
        image[offset..offset + bytes.len()].copy_from_slice(bytes);
    };
    write(0, b"MZ");
    write(0x3c, &0x80_u32.to_le_bytes());
    write(0x80, b"PE\0\0");
    write(0x84, &machine.to_le_bytes());
    write(0x86, &2_u16.to_le_bytes());
    write(0x94, &240_u16.to_le_bytes());
    let (flags, dll_flags): (u16, u16) = if machine == 0xaa64 {
        (0x22, 0x160)
    } else {
        (0x23, 0x100)
    };
    write(0x96, &flags.to_le_bytes());
    let header = 0x98;
    write(header, &0x20b_u16.to_le_bytes());
    write(header + 24, &0x140000000_u64.to_le_bytes());
    write(header + 68, &3_u16.to_le_bytes());
    write(header + 70, &dll_flags.to_le_bytes());
    for (offset, value) in [
        (4, 512),
        (8, 512),
        (16, TEXT),
        (20, TEXT),
        (32, 4096),
        (36, 512),
        (40, 6),
        (48, 6),
        (56, 0x3000),
        (60, 512),
        (72, 0x100000),
        (80, 4096),
        (88, 0x100000),
        (96, 4096),
        (108, 16),
        (120, IMPORTS),
        (124, 40),
        (208, IAT),
        (212, 32),
    ] {
        write(header + offset, &value.to_le_bytes());
    }
    for (section, name, rva, file, flags) in [
        (header + 240, ".text", TEXT, 0x200_u32, 0x60000020_u32),
        (header + 280, ".idata", IMPORTS, 0x400, 0xc0000040),
    ] {
        write(section, name.as_bytes());
        write(section + 8, &512_u32.to_le_bytes());
        write(section + 12, &rva.to_le_bytes());
        write(section + 16, &512_u32.to_le_bytes());
        write(section + 20, &file.to_le_bytes());
        write(section + 36, &flags.to_le_bytes());
    }
    assert!(code.len() <= 512);
    write(0x200, code);
    write(0x400, &(IMPORTS + 40).to_le_bytes());
    write(0x40c, &(IMPORTS + 0x68).to_le_bytes());
    write(0x410, &IAT.to_le_bytes());
    write(0x468, b"msvcrt.dll\0");
    for (i, name) in ["getchar", "printf", "exit"].iter().enumerate() {
        let hint = 0x80 + i * 16;
        let pointer = (IMPORTS + hint as u32).to_le_bytes();
        write(0x428 + i * 8, &pointer);
        write(0x448 + i * 8, &pointer);
        write(0x400 + hint + 2, name.as_bytes());
    }
    write(0x400 + (FORMAT - IMPORTS) as usize, b"%I64u\n\0");
    image
}

fn relative(code: &mut Vec<u8>, opcode: &[u8], target: u32) {
    code.extend(opcode);
    let next = TEXT + code.len() as u32 + 4;
    code.extend(target.wrapping_sub(next).to_le_bytes());
}

fn console(ty: Type, constant: Option<u64>) -> Vec<u8> {
    let mut code = vec![0x48, 0x83, 0xec, 40, 0x31, 0xdb];
    let mut invalid = Vec::new();
    let mut reject = |code: &mut Vec<u8>, condition| {
        code.extend([0x0f, condition]);
        invalid.push(code.len());
        code.extend([0; 4]);
    };
    let token = TEXT + code.len() as u32;
    code.extend([0x31, 0xf6]);
    let skip_space = TEXT + code.len() as u32;
    relative(&mut code, &[0xff, 0x15], IAT);
    code.extend([0x83, 0xf8, 0xff, 0x75, 16, 0x85, 0xdb]);
    reject(&mut code, 0x85);
    code.extend([0x31, 0xc9]);
    relative(&mut code, &[0xff, 0x15], IAT + 16);
    code.extend([0x83, 0xf8, 32]);
    relative(&mut code, &[0x0f, 0x84], skip_space);
    code.extend([0x8d, 0x48, 0xf7, 0x83, 0xf9, 4]);
    relative(&mut code, &[0x0f, 0x86], skip_space);
    code.extend([0x83, 0xf8, b'+', 0x75, 6]);
    relative(&mut code, &[0xff, 0x15], IAT);
    code.extend([0x83, 0xe8, b'0', 0x83, 0xf8, 9]);
    reject(&mut code, 0x87);
    let digit = TEXT + code.len() as u32;
    code.extend([
        0x89, 0xc7, 0x48, 0x89, 0xf0, 0xb9, 10, 0, 0, 0, 0x48, 0xf7, 0xe1,
    ]);
    reject(&mut code, 0x80);
    code.extend([0x48, 0x01, 0xf8]);
    reject(&mut code, 0x82);
    code.extend([0x48, 0x89, 0xc6]);
    relative(&mut code, &[0xff, 0x15], IAT);
    code.extend([0x83, 0xe8, b'0', 0x83, 0xf8, 9]);
    relative(&mut code, &[0x0f, 0x86], digit);
    code.extend([
        0x83, 0xc0, b'0', 0x83, 0xf8, 0xff, 0x74, 17, 0x83, 0xf8, 32, 0x74, 12,
    ]);
    code.extend([0x83, 0xe8, 9, 0x83, 0xf8, 4]);
    reject(&mut code, 0x87);
    code.extend([0x83, 0xf3, 1]);
    let argument = code.len();
    code.extend([0x74, 0, 0x48, 0x85, 0xf6]);
    reject(&mut code, 0x85);
    relative(&mut code, &[0xe9], token);
    code[argument + 1] = (code.len() - argument - 2) as u8;
    if ty == Type::U8 {
        code.extend([0x48, 0x81, 0xfe, 255, 0, 0, 0]);
        reject(&mut code, 0x87);
    }
    if let Some(value) = constant {
        code.extend([0x48, 0xba]);
        code.extend(value.to_le_bytes());
    } else {
        code.extend([0x48, 0x89, 0xf2]);
    }
    relative(&mut code, &[0x48, 0x8d, 0x0d], FORMAT);
    relative(&mut code, &[0xff, 0x15], IAT + 8);
    code.extend([0x85, 0xc0]);
    relative(&mut code, &[0x0f, 0x89], token);
    for offset in invalid {
        let distance = (code.len() - offset - 4) as u32;
        code[offset..offset + 4].copy_from_slice(&distance.to_le_bytes());
    }
    code.extend([0xb9, 4, 0, 0, 0]);
    relative(&mut code, &[0xff, 0x15], IAT + 16);
    code
}
