pub(super) struct Export {
    pub symbol: String,
    pub text: Vec<u8>,
    pub code_size: u64,
}

pub(super) fn object(machine: u16, export: &Export) -> Vec<u8> {
    image(machine, std::slice::from_ref(export), false)
}

pub(super) fn shared(machine: u16, exports: &[Export]) -> Vec<u8> {
    image(machine, exports, true)
}

fn image(machine: u16, exports: &[Export], dynamic: bool) -> Vec<u8> {
    let mut strings = vec![0];
    let mut intern = |s: &str| {
        let index = strings.len() as u32;
        strings.extend(s.as_bytes());
        strings.push(0);
        index
    };
    let text_name = intern(".text");
    let symbols_name = intern(if dynamic { ".dynsym" } else { ".symtab" });
    let strings_name = intern(if dynamic { ".dynstr" } else { ".strtab" });
    let stack_name = intern(".note.GNU-stack");
    let hash_name = dynamic.then(|| intern(".hash"));
    let dynamic_name = dynamic.then(|| intern(".dynamic"));

    let mut bytes = vec![0; 64];
    bytes[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    bytes[16] = if dynamic { 3 } else { 1 };
    bytes[18..20].copy_from_slice(&machine.to_le_bytes());
    bytes[20] = 1;
    bytes[52] = 64;
    bytes[58] = 64;
    bytes[62] = 3;
    if dynamic {
        bytes[32] = 64;
        bytes[54] = 56;
        bytes[56] = 3;
        bytes.resize(64 + 3 * 56, 0);
    }

    let text = bytes.len() as u64;
    let mut symbols = vec![0; 24];
    for export in exports {
        bytes.resize(bytes.len().next_multiple_of(4), 0);
        let address = if dynamic { bytes.len() as u64 } else { 0 };
        symbols.extend(intern(&export.symbol).to_le_bytes());
        symbols.extend([0x12, 0, 1, 0]);
        symbols.extend(address.to_le_bytes());
        symbols.extend(export.code_size.to_le_bytes());
        bytes.extend(&export.text);
    }
    let text_size = bytes.len() as u64 - text;
    bytes.resize(bytes.len().next_multiple_of(8), 0);
    let symtab = bytes.len() as u64;
    bytes.extend(symbols);
    let strtab = bytes.len() as u64;
    bytes.extend(&strings);
    let mut sections = vec![
        (
            text_name, 1u32, 6u64, text, text_size, 0u32, 0u32, 4u64, 0u64,
        ),
        (
            symbols_name,
            if dynamic { 11 } else { 2 },
            0,
            symtab,
            strtab - symtab,
            3,
            1,
            8,
            24,
        ),
        (strings_name, 3, 0, strtab, strings.len() as u64, 0, 0, 1, 0),
    ];
    bytes.resize(bytes.len().next_multiple_of(8), 0);
    if let (Some(hash_name), Some(dynamic_name)) = (hash_name, dynamic_name) {
        let hash = bytes.len() as u64;
        let count = exports.len() as u32 + 1;
        let bucket = [1u32, count, 1, 0];
        for word in bucket.into_iter().chain(2..count).chain([0]) {
            bytes.extend(word.to_le_bytes());
        }
        let hash_size = bytes.len() as u64 - hash;
        sections.push((hash_name, 5, 0, hash, hash_size, 2, 0, 4, 4));
        bytes.resize(bytes.len().next_multiple_of(8), 0);
        let table = bytes.len() as u64;
        for (tag, value) in [
            (4u64, hash),
            (5, strtab),
            (6, symtab),
            (10, strings.len() as u64),
            (11, 24),
            (0, 0),
        ] {
            bytes.extend(tag.to_le_bytes());
            bytes.extend(value.to_le_bytes());
        }
        let size = bytes.len() as u64;
        sections.push((dynamic_name, 6, 0, table, size - table, 3, 0, 8, 16));
        let mut headers = Vec::new();
        for (kind, flags, offset, length, align) in [
            (1u32, 5u32, 0, size, 65536u64),
            (2, 4, table, size - table, 8),
            (0x6474e551, 6, 0, 0, 16),
        ] {
            headers.extend(kind.to_le_bytes());
            headers.extend(flags.to_le_bytes());
            for field in [offset, offset, offset, length, length, align] {
                headers.extend(field.to_le_bytes());
            }
        }
        bytes[64..text as usize].copy_from_slice(&headers);
    } else {
        sections.push((stack_name, 1, 0, bytes.len() as u64, 0, 0, 0, 1, 0));
    }
    let offset = bytes.len() as u64;
    bytes[40..48].copy_from_slice(&offset.to_le_bytes());
    bytes[60] = sections.len() as u8 + 1;
    bytes.extend([0; 64]);
    for (name, kind, flags, offset, size, link, info, align, stride) in sections {
        let address = if dynamic { offset } else { 0 };
        let flags = if dynamic { flags | 2 } else { flags };
        bytes.extend(name.to_le_bytes());
        bytes.extend(kind.to_le_bytes());
        bytes.extend(flags.to_le_bytes());
        bytes.extend(address.to_le_bytes());
        bytes.extend(offset.to_le_bytes());
        bytes.extend(size.to_le_bytes());
        bytes.extend(link.to_le_bytes());
        bytes.extend(info.to_le_bytes());
        bytes.extend(align.to_le_bytes());
        bytes.extend(stride.to_le_bytes());
    }
    bytes
}
