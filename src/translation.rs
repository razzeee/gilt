use gilt::{
    baseline, engine,
    syntax::{self, Kind, Type},
};
use serde_json::{Value, json};
use std::{
    fs,
    time::{Duration, Instant},
};

mod llvm;
mod runtime;
mod scalar;
mod tagged;
mod wide;

pub fn run(args: &[String]) -> Result<bool, Box<dyn std::error::Error>> {
    let [_, source, path] = args else {
        return Err("expected validate-translation SOURCE EXECUTABLE".into());
    };
    let input = crate::read_source(source.as_ref())?;
    let mut report = json!({
        "path": path,
        "execution": "not-run", "source_proof": "not-run", "certificate_replay": "not-run"
    });
    let source = match input {
        Ok(source) => source,
        Err(error) => {
            report["source_sha256"] = error.sha256.into();
            report["diagnostics"] = json!([error.diagnostic]);
            report["translation_validation"] = "not-run".into();
            println!("{report}");
            return Ok(false);
        }
    };
    report["source_sha256"] = baseline::hash(&source).into();
    if source
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("//"))
        .is_some_and(|line| line.starts_with("program"))
    {
        let elf = fs::read(path)?;
        report["sha256"] = baseline::hash(&elf).into();
        let passed = finish(runtime::check(&source, &elf, &mut report), &mut report);
        println!("{report}");
        return Ok(passed);
    }
    let mut program = syntax::parse(&source).map_err(|e| e.message)?;
    engine::validate(&mut program).map_err(|e| e.message)?;
    let elf = fs::read(path)?;
    let passed = validate(&program, &elf, &mut report, Duration::MAX);
    println!("{report}");
    Ok(passed)
}

pub fn validate(
    program: &syntax::Program,
    elf: &[u8],
    report: &mut Value,
    timeout: Duration,
) -> bool {
    report["sha256"] = baseline::hash(elf).into();
    report["inputs_checked"] = 0.into();
    report["translation_timeout_ms"] = json!(u64::try_from(timeout.as_millis()).ok());
    report["protocol"] = "one decimal record per process: 0 <u8> followed by LF and EOF".into();
    finish(check(program, elf, report, timeout), report)
}

fn finish(result: Result<(), Failure>, report: &mut Value) -> bool {
    let status = match result {
        Ok(()) => "passed",
        Err((status, reason)) => {
            if report["reason"].is_null() {
                report["reason"] = reason.into();
            }
            status
        }
    };
    report["translation_validation"] = status.into();
    status == "passed"
}

type Failure = (&'static str, &'static str);

fn relative_target(code: &[u8], at: usize) -> Option<usize> {
    let displacement = i32::from_le_bytes(code.get(at..)?.get(..4)?.try_into().ok()?);
    (at + 4).checked_add_signed(displacement as isize)
}

fn check(
    program: &syntax::Program,
    elf: &[u8],
    report: &mut Value,
    timeout: Duration,
) -> Result<(), Failure> {
    let start = Instant::now();
    let timed_out = (
        "timed-out",
        "translation validation exceeded its time limit",
    );
    let unsupported = (
        "unsupported",
        "expected one function with one u8 or 1 to 16 u64 arguments and a matching integer or bool result",
    );
    let [f] = program.functions.as_slice() else {
        if program.functions.len() >= 2 && program.functions.iter().all(wide::signature) {
            return wide::calls::check(program, elf, report, start, timeout);
        }
        return Err(unsupported);
    };
    if matches!(
        f.params.as_slice(),
        [(_, Type::Option(_) | Type::Result(..))]
    ) {
        return tagged::check(f, elf, report, start, timeout);
    }
    if wide::signature(f) {
        report["protocol"] = format!(
            "one decimal record per process: 0{} followed by LF and EOF",
            " <u64>".repeat(f.params.len())
        )
        .into();
        report["function"] = json!(f.name);
        report["expression"] = json!({"start": f.body.start, "end": f.body.end});
        return wide::check(program, f, elf, report, start, timeout);
    }
    direct_metadata(report, "linux-x86-64-u8-v1");
    let [(arg, Type::U8)] = f.params.as_slice() else {
        return Err(unsupported);
    };
    if !matches!(f.returns, Type::U8 | Type::Bool)
        || !f.requires.is_empty()
        || !scalar::supported(&f.body)
    {
        return Err(unsupported);
    }
    report["function"] = json!(f.name);
    report["expression"] = json!({"start": f.body.start, "end": f.body.end});
    enum Runner<'a> {
        Direct(&'a [u8]),
        Linked(llvm::Comparison),
    }
    let runner = match load(elf, 16) {
        Some(code) => Runner::Direct(code),
        None if elf.get(16..18) == Some(&[3, 0]) => Runner::Linked(llvm::decode(elf, f, report)?),
        None => {
            return Err((
                "unsupported",
                "expected a single executable Linux x86-64 ELF segment",
            ));
        }
    };
    let mut traps = 0;
    for input in 0..=u8::MAX {
        if start.elapsed() >= timeout {
            return Err(timed_out);
        }
        let env = engine::Env::from([(arg.clone(), engine::Value::Number(input.into()))]);
        let (expected, stdout, status) = match engine::eval(&f.body, &env, program, false) {
            Ok(value) => {
                let expected = json!(value);
                let text = match value {
                    engine::Value::Bool(b) => u8::from(b).to_string(),
                    _ => expected.to_string(),
                };
                (expected, format!("{text}\n"), 0)
            }
            Err(error) if error.code == "arithmetic" => {
                traps += 1;
                (json!("arithmetic trap"), String::new(), 3)
            }
            Err(_) => return Err(("incomplete", "source evaluation failed")),
        };
        report["input"] = input.into();
        let mut trace = Vec::new();
        let result = match &runner {
            Runner::Direct(code) => simulate(code, format!("0 {input}\n").as_bytes(), &mut trace),
            Runner::Linked(cmp) => cmp.simulate(input),
        };
        let failure = match result {
            Ok((output, exit)) => {
                report["inputs_checked"] = (u16::from(input) + 1).into();
                if exit == status && output == stdout.as_bytes() {
                    continue;
                }
                report["actual"] = json!(String::from_utf8_lossy(&output));
                report["exit"] = exit.into();
                ("failed", "output or exit status differs from source")
            }
            Err(failure @ ("failed", _)) => failure,
            Err(other) => return Err(other),
        };
        let expr =
            scalar::divergence(&f.body, &env, program, &mut trace.into_iter()).unwrap_or(&f.body);
        report["expression"] = json!({"start": expr.start, "end": expr.end});
        report["expected"] = expected;
        report["expected_exit"] = status.into();
        return Err(failure);
    }
    report["arithmetic_traps"] = traps.into();
    report.as_object_mut().unwrap().remove("input");
    if start.elapsed() >= timeout {
        return Err(timed_out);
    }
    Ok(())
}

fn direct_metadata(report: &mut Value, checker: &str) {
    report["translation_checker"] = checker.into();
    report["translation_trust"] = json!([
        "source parser, type checker and source evaluation",
        "Linux x86-64 instruction decoder",
        "fixed decimal I/O routines with successful reads and full writes"
    ]);
}

fn load(elf: &[u8], buffer: u8) -> Option<&[u8]> {
    let header = elf.get(..120)?;
    let word = |offset| u64::from_le_bytes(header[offset..offset + 8].try_into().unwrap());
    if header[..7] != *b"\x7fELF\x02\x01\x01"
        || header[16..24] != [2, 0, 62, 0, 1, 0, 0, 0]
        || word(24) != 0x400078
        || word(32) != 64
        || header[52..58] != [64, 0, 56, 0, 1, 0]
        || header[64..72] != [1, 0, 0, 0, 5, 0, 0, 0]
        || word(72) != 0
        || word(80) != 0x400000
        || word(96) != elf.len() as u64
        || word(104) != word(96)
        || word(112) != 4096
    {
        return None;
    }
    elf[120..].strip_prefix(&[0x48, 0x83, 0xec, buffer])
}

fn simulate(
    code: &[u8],
    input: &[u8],
    trace: &mut Vec<scalar::Event>,
) -> Result<(Vec<u8>, u32), Failure> {
    const SETUP_STDIN: &[u8] = &[0x48, 0x89, 0xe6, 0x31, 0xff, 0xba, 1, 0, 0, 0, 0x31, 0xed];
    const READ_AND_TEST: &[u8] = &[0x31, 0xc0, 0x0f, 5, 0x85, 0xc0, 0x0f, 0x88];
    const WRITE_AND_COMPARE: &[u8] = &[
        0x48, 0x8d, 0x54, 0x24, 16, 0x48, 0x29, 0xf2, 0xbf, 1, 0, 0, 0, 0x89, 0xf8, 0x0f, 5, 0x39,
        0xd0, 0x0f, 0x84,
    ];
    let unknown = (
        "unsupported",
        "unsupported instruction, operand or control flow",
    );
    let mut pc = 0usize;
    let mut calls = Vec::new();
    let mut input = input.iter();
    let mut output = Vec::new();
    let mut buffer = [None; 16];
    let (mut eax, mut ebx, mut ebp) = (None::<u32>, None::<u32>, None::<u32>);
    let mut reading = false;
    let mut cursor = None::<usize>;
    let mut divisor = None::<u32>;
    let mut remainder = None::<u8>;
    let mut budget = 0..1024;
    while budget.next().is_some() {
        let bytes = code.get(pc..).ok_or(unknown)?;
        let imm = |n| -> Result<u32, Failure> {
            Ok(u32::from_le_bytes(
                bytes.get(n..n + 4).ok_or(unknown)?.try_into().unwrap(),
            ))
        };
        let jump = |n: usize| {
            (pc + n + 4)
                .checked_add_signed(imm(n)? as i32 as isize)
                .ok_or(unknown)
        };
        pc += match bytes {
            [0x53, ..] | [0x48, 0xb8 | 0x81, ..] if reading && calls.is_empty() => {
                let (next, result) =
                    scalar::decode(code, pc, ebx.ok_or(unknown)?, trace, &mut budget)?;
                pc = next;
                eax = result;
                continue;
            }
            _ if calls.is_empty() && bytes.starts_with(SETUP_STDIN) => {
                reading = true;
                divisor = None;
                cursor = Some(0);
                remainder = None;
                ebp = Some(0);
                SETUP_STDIN.len()
            }
            [0xe8, ..] if calls.len() < 2 => {
                calls.push(pc + 5);
                pc = jump(1)?;
                continue;
            }
            [0xc3, ..] => {
                pc = calls.pop().ok_or(unknown)?;
                continue;
            }
            _ if reading
                && bytes.starts_with(READ_AND_TEST)
                && bytes.get(12..14) == Some(&[0x0f, 0x84]) =>
            {
                eax = Some(if let Some(&byte) = input.next() {
                    buffer[0] = Some(byte);
                    1
                } else {
                    0
                });
                divisor = None;
                if eax == Some(0) {
                    pc = jump(14)?;
                    continue;
                }
                18
            }
            [0x0f, 0xb6, 6, ..] if reading => {
                eax = Some(buffer[0].ok_or(unknown)?.into());
                3
            }
            [0x85, reg, 0x0f, cond, ..] | [0x3c, reg, 0x0f, cond, ..] => {
                let (a, b, sign) = match (bytes[0], *reg) {
                    (0x85, 0xdb) => (ebx.ok_or(unknown)?, 0, 1 << 31),
                    (0x85, 0xc0) => (eax.ok_or(unknown)?, 0, 1 << 31),
                    (0x3c, n) => (eax.ok_or(unknown)? & 255, n.into(), 128),
                    _ => return Err(unknown),
                };
                let take = match cond {
                    0x82 => a < b,
                    0x84 => a == b,
                    0x85 => a != b,
                    0x87 => a > b,
                    0x88 => a.wrapping_sub(b) & sign != 0,
                    _ => return Err(unknown),
                };
                if take {
                    pc = jump(4)?;
                    continue;
                }
                8
            }
            [0x31, 0xdb, ..] => {
                ebx = Some(0);
                2
            }
            [0x2c, n, ..] | [0xb0, n, ..] => {
                let a = eax.ok_or(unknown)?;
                let low = if bytes[0] == 0x2c {
                    (a as u8).wrapping_sub(*n)
                } else {
                    *n
                };
                eax = Some(a & !255 | u32::from(low));
                2
            }
            [0xff, 0xc8, ..] => {
                eax = Some(eax.ok_or(unknown)?.wrapping_sub(1));
                2
            }
            [0x6b, 0xdb, n, 1, 0xc3, ..] => {
                ebx = Some(
                    ebx.ok_or(unknown)?
                        .wrapping_mul(*n as i8 as u32)
                        .wrapping_add(eax.ok_or(unknown)?),
                );
                5
            }
            [0x81, 0xfb, _, _, _, _, 0x0f, 0x87, ..] => {
                if ebx.ok_or(unknown)? > imm(2)? {
                    pc = jump(8)?;
                    continue;
                }
                12
            }
            [0xbd, ..] => {
                ebp = Some(imm(1)?);
                5
            }
            [0xb8, ..] => {
                eax = Some(imm(1)?);
                5
            }
            [0x89, 0xd8, ..] => {
                eax = ebx;
                2
            }
            [0x48, 0x83, 0xc6, 15, 0xc6, 6, n, 0xb9, ..] if reading => {
                reading = false;
                cursor = Some(15);
                buffer[15] = Some(*n);
                divisor = Some(imm(8)?);
                12
            }
            [0x31, 0xd2, 0xf7, 0xf1, 0x80, 0xc2, n, ..] => {
                let a = eax.ok_or(unknown)?;
                let d = divisor.filter(|&d| d != 0).ok_or(unknown)?;
                eax = Some(a / d);
                remainder = Some(((a % d) as u8).wrapping_add(*n));
                7
            }
            [0x48, 0xff, 0xce, 0x88, 0x16, ..] => {
                let pos = cursor.and_then(|i| i.checked_sub(1)).ok_or(unknown)?;
                buffer[pos] = Some(remainder.ok_or(unknown)?);
                cursor = Some(pos);
                5
            }
            _ if calls.is_empty() && !reading && bytes.starts_with(WRITE_AND_COMPARE) => {
                let start = cursor.ok_or(unknown)?;
                for byte in &buffer[start..] {
                    output.push(byte.ok_or(unknown)?);
                }
                eax = Some((16 - start) as u32);
                divisor = None;
                remainder = None;
                pc = jump(WRITE_AND_COMPARE.len())?;
                continue;
            }
            [0x89, 0xef, 0xb8, 60, 0, 0, 0, 0x0f, 5, ..] => {
                return Ok((output, ebp.ok_or(unknown)?));
            }
            _ => return Err(unknown),
        };
    }
    Err(("incomplete", "instruction budget exhausted"))
}
