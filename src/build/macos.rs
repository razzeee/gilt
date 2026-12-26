use sha2::{Digest, Sha256};

pub(super) mod x86_64;

const ENTRY: u32 = 0x400;
const PAGE: u32 = 16384;
const HASH_PAGE: u32 = 4096;
const SIGNATURE_HEADER: u32 = 24;
const HASH_OFFSET: u32 = 104;

fn words(image: &mut Vec<u8>, values: &[u32]) {
    image.extend(values.iter().flat_map(|v| v.to_le_bytes()));
}

fn name(image: &mut Vec<u8>, value: &str, width: usize) {
    let end = image.len() + width;
    image.extend(value.as_bytes());
    image.resize(end, 0);
}

pub(super) fn executable(code: Vec<u32>) -> Vec<u8> {
    let mut bytes = Vec::new();
    words(&mut bytes, &code);
    image(&bytes, 0x0100000c, 0)
}

fn image(code: &[u8], cpu: u32, subtype: u32) -> Vec<u8> {
    let code_size = code.len() as u32;
    let text_size = (ENTRY + code_size).next_multiple_of(PAGE);
    let signature = text_size + 16;
    let pages = signature.div_ceil(HASH_PAGE);
    let signature_size = SIGNATURE_HEADER + HASH_OFFSET + pages * 32;
    let link_size = 16 + signature_size;
    let mut image = Vec::new();
    words(
        &mut image,
        &[0xfeedfacf, cpu, subtype, 2, 12, 0, 0x200085, 0],
    );

    words(&mut image, &[0x19, 72]);
    name(&mut image, "__PAGEZERO", 16);
    words(&mut image, &[0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]);
    words(&mut image, &[0x19, 152]);
    name(&mut image, "__TEXT", 16);
    words(
        &mut image,
        &[0, 1, text_size, 0, 0, 0, text_size, 0, 5, 5, 1, 0],
    );
    name(&mut image, "__text", 16);
    name(&mut image, "__TEXT", 16);
    words(
        &mut image,
        &[ENTRY, 1, code_size, 0, ENTRY, 2, 0, 0, 0x80000400, 0, 0, 0],
    );
    words(&mut image, &[0x19, 72]);
    name(&mut image, "__LINKEDIT", 16);
    words(
        &mut image,
        &[
            text_size,
            1,
            link_size.next_multiple_of(PAGE),
            0,
            text_size,
            0,
            link_size,
            0,
            1,
            1,
            0,
            0,
        ],
    );

    words(&mut image, &[0x80000022, 48]);
    words(&mut image, &[0; 10]);
    words(&mut image, &[2, 24, text_size, 0, text_size, 16]);
    words(&mut image, &[11, 80]);
    words(&mut image, &[0; 18]);
    words(&mut image, &[14, 32, 12]);
    name(&mut image, "/usr/lib/dyld", 20);
    words(&mut image, &[0x1b, 24]);
    let uuid = image.len();
    image.extend([0; 16]);
    words(&mut image, &[0x32, 24, 1, 0xb0000, 0xb0000, 0]);
    words(&mut image, &[0x80000028, 24, ENTRY, 0, 0, 0]);
    words(&mut image, &[12, 56, 24, 2, 0x10000, 0x10000]);
    name(&mut image, "/usr/lib/libSystem.B.dylib", 32);
    words(&mut image, &[0x1d, 16, signature, signature_size]);
    let command_size = image.len() as u32 - 32;
    image[20..24].copy_from_slice(&command_size.to_le_bytes());
    image.resize(ENTRY as usize, 0);
    image.extend(code);
    let digest = Sha256::digest(&image);
    image[uuid..uuid + 16].copy_from_slice(&digest[..16]);
    image.resize(signature as usize, 0);

    let mut blob = Vec::new();
    let directory = [
        0xfade0cc0u32,
        signature_size,
        1,
        0,
        SIGNATURE_HEADER,
        0,
        0xfade0c02,
        signature_size - SIGNATURE_HEADER,
        0x20400,
        0x20002,
        HASH_OFFSET,
        88,
        0,
        pages,
        signature,
        0x2002000c,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        text_size,
        0,
        1,
    ];
    blob.extend(directory.into_iter().flat_map(u32::to_be_bytes));
    name(&mut blob, "program", 16);
    for page in image.chunks(HASH_PAGE as usize) {
        blob.extend(Sha256::digest(page));
    }
    image.extend(blob);
    image
}
