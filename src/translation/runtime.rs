use super::Failure;
use gilt::{
    baseline,
    runtime::bounded::{self, Error, Program},
};
use serde_json::{Value, json};

const UNKNOWN: Failure = (
    "unsupported",
    "unsupported runtime instruction, address or branch",
);
const STEPS: usize = 512;
const STACK: usize = 16;
const BASE: u64 = 0x420000;
const MAX_ARG: u64 = 4;
const HELPERS: &str = "93911b91371b27d1adb473ee067e277a849aa9b8afe61601c85c234a3311cfc9";

fn source_error(e: Error) -> Failure {
    match e {
        Error::Limit(reason) => ("incomplete", reason),
        _ => ("unsupported", "unsupported bounded runtime source"),
    }
}

pub(super) fn check(source: &str, elf: &[u8], report: &mut Value) -> Result<(), Failure> {
    report["function"] = "program".into();
    report["translation_checker"] = "linux-x86-64-bounded-runtime-v1".into();
    report["translation_trust"] = json!([
        "runtime source parser and bounded interpreter",
        "Linux x86-64 decoder and initially zeroed array segment",
        "fixed decimal argument, output and exit helpers with full writes"
    ]);
    report["protocol"] = "one decimal argv[1], successful stdout writes".into();
    report["inputs_checked"] = 0.into();
    report["bounds"] = json!({
        "arg1":[0,MAX_ARG], "loop_iterations":bounded::ITERATIONS, "stdout_bytes":bounded::OUTPUT,
        "array_u64":bounded::CELLS, "local_u64":bounded::LOCALS, "stack_u64":STACK,
        "decoded_operations":STEPS,
    });
    report["trusted_runtime_helpers_sha256"] = HELPERS.into();
    let program = Program::new(source).map_err(|error| {
        if let Error::Invalid(d) = error {
            report["diagnostic"] = json!(d);
            report["expression"] = json!({"start": d.start, "end": d.end});
            let reason = format!("{}: {} at {}", d.code, d.message, d.location(source));
            eprintln!("{reason}");
            report["reason"] = reason.into();
            ("failed", "invalid runtime source")
        } else {
            source_error(error)
        }
    })?;
    report["array_length"] = program.cells.into();
    let code = load(elf, program.cells)?;
    for arg in 0..=MAX_ARG {
        report["input"] = arg.into();
        let expected = program.evaluate(arg).map_err(source_error)?;
        let (actual, exit, assertion_failed) = simulate(code, arg, program.cells, report)
            .inspect_err(|(status, _)| {
                if *status == "failed" {
                    expression(report, source, program.store);
                }
            })?;
        report["inputs_checked"] = (arg + 1).into();
        if actual != expected.stdout || exit != expected.exit {
            let at = if assertion_failed && expected.stdout.starts_with(&actual) {
                program.assertion
            } else {
                let mut lines = actual.lines();
                expected
                    .stdout
                    .lines()
                    .position(|line| lines.next() != Some(line))
                    .map_or(expected.at, |i| expected.prints[i])
            };
            expression(report, source, at);
            report["actual"] = actual.into();
            report["exit"] = exit.into();
            report["expected"] = expected.stdout.into();
            report["expected_exit"] = expected.exit.into();
            return Err(("failed", "output or exit status differs from source"));
        }
    }
    report.as_object_mut().unwrap().remove("input");
    Ok(())
}

fn expression(report: &mut Value, source: &str, at: usize) {
    let end = source[at..].find(';').map_or(source.len(), |n| at + n);
    report["expression"] = json!({"start":at, "end":end});
}

fn load(elf: &[u8], cells: usize) -> Result<&[u8], Failure> {
    let bad = (
        "unsupported",
        "expected a direct Linux x86-64 runtime ELF and known I/O helpers",
    );
    let header = elf.get(..176).ok_or(bad)?;
    let word = |n| u64::from_le_bytes(header[n..n + 8].try_into().unwrap());
    let len = elf.len() as u64;
    if header[..7] != *b"\x7fELF\x02\x01\x01"
        || header[16..24] != [2, 0, 62, 0, 1, 0, 0, 0]
        || word(24) != 0x4000b0
        || word(32) != 64
        || header[52..58] != [64, 0, 56, 0, 2, 0]
        || word(64) != 0x500000001
        || word(72) != 0
        || word(80) != 0x400000
        || word(96) != len
        || word(104) != len
        || len > BASE - 0x400000
        || word(112) != 4096
        || word(120) != 0x600000001
        || word(128) != 0
        || word(136) != BASE
        || word(152) != 0
        || word(160) != cells as u64 * 8
        || word(168) != 4096
    {
        return Err(bad);
    }
    let (code, helpers) = elf.split_at(elf.len().checked_sub(178).ok_or(bad)?);
    if baseline::hash(helpers) != HELPERS {
        return Err(bad);
    }
    code.get(176..).ok_or(bad)
}

fn simulate(
    code: &[u8],
    arg: u64,
    cells: usize,
    report: &mut Value,
) -> Result<(String, u8, bool), Failure> {
    let [0x48, 0x89, 0xe6, 0x48, 0x81, 0xec, size, 0, 0, 0, ..] = code else {
        return Err(UNKNOWN);
    };
    if size % 8 != 0 || usize::from(*size) > bounded::LOCALS * 8 {
        return Err(("incomplete", "machine local memory bound exceeded"));
    }
    let mut vars = vec![None; usize::from(*size) / 8];
    let mut array = vec![0u64; cells];
    let mut stack = Vec::<u64>::new();
    let mut stdout = String::new();
    let mut pc = 10usize;
    let trap = code.len() + 98;
    let mut backedges = 0;
    let mut entries = std::collections::BTreeMap::new();
    for _ in 0..STEPS {
        if pc == trap {
            return Ok((stdout, 2, false));
        }
        let bytes = code.get(pc..).ok_or(UNKNOWN)?;
        let imm = |n| -> Result<u32, Failure> {
            Ok(u32::from_le_bytes(
                bytes.get(n..n + 4).ok_or(UNKNOWN)?.try_into().unwrap(),
            ))
        };
        let jump = |n: usize| super::relative_target(code, pc + n).ok_or(UNKNOWN);
        let next = match bytes {
            [0x48, 0xb8, value @ ..] if value.get(8) == Some(&0x50) => {
                stack.push(u64::from_le_bytes(value[..8].try_into().unwrap()));
                pc + 11
            }
            [0x58, 0x48, 0x3b, 6, 0x0f, 0x83, ..]
                if bytes.get(10..18) == Some(&[0x48, 0x8b, 0x7c, 0xc6, 8, 0x31, 0xdb, 0xe8])
                    && bytes.get(22) == Some(&0x53)
                    && jump(6)? == trap
                    && jump(18)? == code.len() + 112 =>
            {
                match stack.pop() {
                    Some(1) => stack.push(arg),
                    Some(2..) => return Ok((stdout, 2, false)),
                    _ => return Err(UNKNOWN),
                }
                pc + 23
            }
            [op @ (0xff | 0x8f), mode, ..]
                if (*op, *mode) == (0xff, 0xb6) || (*op, *mode) == (0x8f, 0x86) =>
            {
                let offset = -(imm(2)? as i32 as i64);
                if offset <= 0 || offset % 8 != 0 {
                    return Err(UNKNOWN);
                }
                let slot = vars.get_mut(offset as usize / 8 - 1).ok_or(UNKNOWN)?;
                if *op == 0xff {
                    stack.push(slot.ok_or(UNKNOWN)?);
                } else {
                    *slot = Some(stack.pop().ok_or(UNKNOWN)?);
                }
                pc + 6
            }
            [0xb9, _, _, _, _, 0xbf, ..]
                if u64::from(imm(6)?) == BASE
                    && bytes.get(10..15) == Some(&[0x31, 0xc0, 0xf3, 0x48, 0xab]) =>
            {
                array
                    .get_mut(..imm(1)? as usize)
                    .ok_or(("incomplete", "array clear exceeds memory bound"))?
                    .fill(0);
                pc + 15
            }
            [0x59, 0x58, 0x48, 0x39, 0xc8, 0x0f, cc, ..]
                if bytes.get(7..12) == Some(&[0xc0, 0x0f, 0xb6, 0xc0, 0x50]) =>
            {
                let b = stack.pop().ok_or(UNKNOWN)?;
                let a = stack.pop().ok_or(UNKNOWN)?;
                stack.push(
                    match cc {
                        0x92 => a < b,
                        0x94 => a == b,
                        0x95 => a != b,
                        0x96 => a <= b,
                        _ => return Err(UNKNOWN),
                    }
                    .into(),
                );
                pc + 12
            }
            [0x59, 0x58, 0x48, 1, 0xc8, 0x0f, 0x82, _, _, _, _, 0x50, ..] if jump(7)? == trap => {
                let b = stack.pop().ok_or(UNKNOWN)?;
                let a = stack.pop().ok_or(UNKNOWN)?;
                let Some(sum) = a.checked_add(b) else {
                    return Ok((stdout, 2, false));
                };
                stack.push(sum);
                pc + 12
            }
            [0x58, 0x48, 0x85, 0xc0, 0x0f, 0x84, ..] => {
                if stack.pop().ok_or(UNKNOWN)? == 0 {
                    if jump(6)? == trap {
                        return Ok((stdout, 2, true));
                    }
                    jump(6)?
                } else {
                    let count = entries.entry(pc).or_insert(0);
                    *count += 1;
                    if *count > bounded::ITERATIONS {
                        return Err(("incomplete", "machine loop bound exceeded"));
                    }
                    pc + 10
                }
            }
            [0xe9, ..] => jump(1)?,
            [0xb9, _, _, _, _, 0x5a, 0x58, ..]
                if bytes.get(7..12) == Some(&[0x48, 0x39, 0xc8, 0x0f, 0x83])
                    && bytes.get(16..20) == Some(&[0x48, 0x89, 0x14, 0xc5]) =>
            {
                let value = stack.pop().ok_or(UNKNOWN)?;
                let i = stack.pop().ok_or(UNKNOWN)?;
                if i >= u64::from(imm(1)?) {
                    jump(12)?
                } else {
                    let address = (imm(20)? as i32 as u64).wrapping_add(i * 8);
                    if !(BASE..=BASE + (cells as u64 - 1) * 8).contains(&address) {
                        report["address"] = address.into();
                        report["instruction_offset"] = (176 + pc + 16).into();
                        return Err(("failed", "out-of-bounds array write"));
                    }
                    if !address.is_multiple_of(8) {
                        return Err(UNKNOWN);
                    }
                    array[((address - BASE) / 8) as usize] = value;
                    pc + 24
                }
            }
            [0xb9, _, _, _, _, 0x58, ..]
                if bytes.get(6..11) == Some(&[0x48, 0x39, 0xc8, 0x0f, 0x83])
                    && bytes.get(15..18) == Some(&[0xff, 0x34, 0xc5]) =>
            {
                let i = stack.pop().ok_or(UNKNOWN)?;
                if i >= u64::from(imm(1)?) {
                    jump(11)?
                } else {
                    if u64::from(imm(18)?) != BASE {
                        return Err(UNKNOWN);
                    }
                    stack.push(
                        *array
                            .get(i as usize)
                            .ok_or(("incomplete", "array read exceeds memory bound"))?,
                    );
                    pc + 22
                }
            }
            [0x58, 0xbf, 1, 0, 0, 0, 0xe8, ..] if jump(7)? == code.len() => {
                stdout.push_str(&format!("{}\n", stack.pop().ok_or(UNKNOWN)?));
                if stdout.len() > bounded::OUTPUT {
                    return Err(("incomplete", "machine output bound exceeded"));
                }
                pc + 11
            }
            [0x31, 0xed, 0xe9, ..] if jump(3)? == trap + 5 => return Ok((stdout, 0, false)),
            _ => return Err(UNKNOWN),
        };
        if next <= pc {
            backedges += 1;
            if backedges > bounded::ITERATIONS {
                return Err(("incomplete", "machine loop bound exceeded"));
            }
        }
        if stack.len() > STACK {
            return Err(("incomplete", "machine stack bound exceeded"));
        }
        pc = next;
    }
    Err(("incomplete", "machine operation bound exceeded"))
}
