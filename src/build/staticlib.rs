use super::object;
use gilt::syntax::Program;
use std::{io::Write, path::Path};

pub(super) fn build(
    program: &Program,
    dir: &Path,
) -> Result<[serde_json::Value; 2], Box<dyn std::error::Error>> {
    if program.functions.is_empty() {
        return Err("direct staticlib requires at least one function".into());
    }
    let mut header = String::new();
    let mut members = Vec::new();
    let mut offsets = Vec::new();
    let mut names = Vec::new();
    for (i, function) in program.functions.iter().enumerate() {
        let (symbol, bytes) = object::emit(program, function, &mut header)?;
        names.extend(symbol.as_bytes());
        names.push(0);
        offsets.push(members.len());
        append(&mut members, &format!("{i}.o/"), &bytes)?;
    }

    let mut archive = b"!<arch>\n".to_vec();
    let mut index = u32::try_from(offsets.len())?.to_be_bytes().to_vec();
    let size = index.len() + 4 * offsets.len() + names.len();
    let first = archive.len() + 60 + size.next_multiple_of(2);
    for offset in offsets {
        index.extend(u32::try_from(first + offset)?.to_be_bytes());
    }
    index.extend(names);
    append(&mut archive, "/", &index)?;
    archive.append(&mut members);
    object::write(dir, "libprogram.a", archive, header)
}

fn append(archive: &mut Vec<u8>, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    writeln!(
        archive,
        "{name:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`",
        0,
        0,
        0,
        "644",
        bytes.len()
    )?;
    archive.extend(bytes);
    if bytes.len() % 2 == 1 {
        archive.push(b'\n');
    }
    Ok(())
}
