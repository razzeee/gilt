use super::{Duration, Failure, Kind, Type, baseline, scalar, syntax};
use serde_json::{Value, json};

const UNKNOWN: Failure = (
    "unsupported",
    "unrecognized linked LLVM runner or entry linkage",
);
const INSTRUCTION: Failure = ("unsupported", "unsupported LLVM comparison instruction");
const CALL_RUNNER: &str = "4440e5567bf9a08e0dd631eef41ed6fc1277794b492c3568ad13c3b9fad444ca";
const INLINE_RUNNER: &str = "f8bb6a4c1ffb3c12c8dd514b06a2107b2aa321ba8ed362d26ff91d19a9769ad2";

fn relative(elf: &[u8], displacement: usize) -> Result<usize, Failure> {
    let offset = i32::from_le_bytes(elf[displacement..displacement + 4].try_into().unwrap());
    (displacement + 4)
        .checked_add_signed(offset as isize)
        .ok_or(UNKNOWN)
}

pub(super) struct Comparison {
    condition: u8,
    immediate: u64,
}

impl Comparison {
    pub(super) fn simulate(&self, input: u8) -> Result<(Vec<u8>, u32), Failure> {
        let value = scalar::condition(self.condition, input.into(), self.immediate)?;
        Ok((vec![b'0' + u8::from(value), b'\n'], 0))
    }
}

pub(super) fn decode(
    elf: &[u8],
    f: &syntax::Function,
    report: &mut Value,
    timeout: Duration,
) -> Result<Comparison, Failure> {
    report["translation_checker"] = "llvm-linux-x86_64-u8-v1".into();
    report["certificate_replay"] = "not-run".into();
    report["translation_timeout_ms"] = json!(u64::try_from(timeout.as_millis()).ok());
    report["translation_trust"] = json!([
        "source parser, type checker, interpreter and x86-64 decoder",
        "Linux ELF loader, dynamic linker and System V AMD64 startup",
        "fixed decimal runner and libc getchar, printf, ferror, fflush and exit with successful I/O"
    ]);
    if f.returns != Type::Bool
        || !matches!(&f.body.kind, Kind::Binary(_, x, n)
        if matches!(x.kind, Kind::Name(_)) && matches!(n.kind, Kind::Number(_)))
    {
        return Err((
            "unsupported",
            "expected a u8 argument compared with a literal",
        ));
    }
    let image = elf.get(..0x2034).ok_or(UNKNOWN)?;
    if image[24..32] != 0x1090u64.to_le_bytes() || image[0x10a8..0x10ab] != [0x48, 0x8d, 0x3d] {
        return Err(UNKNOWN);
    }
    let main = relative(image, 0x10ab)?;
    let (body, runner, linkage) = match main {
        0x1360
            if image[main + 0x45..main + 0x49] == [0x48, 0x89, 0xc7, 0xe8]
                && relative(image, main + 0x49)? == 0x1350
                && image[main + 0x4d..main + 0x50] == [0x48, 0x89, 0xc6] =>
        {
            (0x1350..0x135d, CALL_RUNNER, "call")
        }
        0x1180
            if image[0x1220..0x1225] == [0x49, 0x09, 0xee, 0x0f, 0x85]
                && relative(image, 0x1225)? == 0x12cc
                && image[0x12a7..0x12a9] == [0x73, 0x5a]
                && image[0x12b3..0x12b9] == [0x48, 0x89, 0xdf, 0x31, 0xc0, 0xe8]
                && relative(image, 0x12b9)? == 0x1040 =>
        {
            (0x12a9..0x12b3, INLINE_RUNNER, "inline")
        }
        _ => return Err(UNKNOWN),
    };
    let build_id = 0x328..0x33c;
    let fixed = [
        &image[..build_id.start],
        &image[build_id.end..body.start],
        &image[body.end..],
    ]
    .concat();
    if baseline::hash(fixed) != runner {
        return Err(UNKNOWN);
    }
    report["runner_sha256"] = runner.into();
    report["entry_linkage"] = linkage.into();
    report["instruction_offset"] = body.start.into();
    let (imm, condition) = match image[body] {
        [
            0x48,
            0x83,
            0xff,
            n,
            0x0f,
            cc,
            0xc0,
            0x24,
            1,
            0x0f,
            0xb6,
            0xc0,
            0xc3,
        ]
        | [0x31, 0xf6, 0x49, 0x83, 0xfe, n, 0x40, 0x0f, cc, 0xc6]
            if (0x92..=0x97).contains(&cc) =>
        {
            (n as i8 as u64, cc)
        }
        _ => return Err(INSTRUCTION),
    };
    Ok(Comparison {
        condition: condition & 15,
        immediate: imm,
    })
}
