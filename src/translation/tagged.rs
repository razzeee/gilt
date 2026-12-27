use super::{Failure, Kind, Type, load, wide};
use gilt::syntax::{Arm, Case, Function, Scalar};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const UNKNOWN: Failure = (
    "unsupported",
    "unsupported tagged instruction or control flow",
);
const SOURCE: Failure = (
    "unsupported",
    "expected one Option<u8>, Option<u64> or mixed u8/u64 Result match without requires, returning constructors with literal or bound payloads",
);

#[derive(PartialEq)]
enum Word {
    Payload,
    Constant(u64),
}

#[derive(PartialEq)]
struct Output {
    tag: u64,
    value: Word,
}

impl Output {
    fn text(&self, payload: u64) -> String {
        let value = match self.value {
            Word::Payload => payload,
            Word::Constant(n) => n,
        };
        if self.tag == 2 {
            format!("{value}\n")
        } else {
            format!("{} {value}\n", self.tag)
        }
    }
}

fn source(arm: &Arm) -> Result<Output, Failure> {
    let Kind::Construct(case, inner) = &arm.body.kind else {
        return Err(SOURCE);
    };
    let tag = match case {
        Case::None | Case::Ok => 0,
        Case::Some | Case::Err => 1,
    };
    let value = match inner.as_deref().map(|e| &e.kind) {
        None => Word::Constant(0),
        Some(Kind::Number(n)) => Word::Constant(n.try_into().map_err(|_| SOURCE)?),
        Some(Kind::Name(n)) if arm.binding.as_ref() == Some(n) => Word::Payload,
        _ => return Err(SOURCE),
    };
    Ok(Output { tag, value })
}

struct Image {
    tag_max: u64,
    payload_max: [u64; 2],
    outputs: [Output; 2],
    rejection: u8,
}

impl Image {
    fn disagreement(&self, actual: &Self) -> Option<(u64, u64)> {
        if self.tag_max != actual.tag_max {
            return Some((self.tag_max.min(actual.tag_max) + 1, 0));
        }
        if self.rejection != actual.rejection {
            return Some((self.tag_max + 1, 0));
        }
        for i in 0..2 {
            let max = self.payload_max[i];
            if max != actual.payload_max[i] {
                return Some((i as u64, max.min(actual.payload_max[i]) + 1));
            }
            if self.outputs[i] != actual.outputs[i] {
                if self.outputs[i].text(0) != actual.outputs[i].text(0) {
                    return Some((i as u64, 0));
                }
                if max > 0 {
                    return Some((i as u64, 1));
                }
            }
        }
        None
    }

    fn outcome(&self, tag: u64, payload: u64) -> (String, u8) {
        let index = usize::from(tag != 0);
        if tag > self.tag_max || payload > self.payload_max[index] {
            (String::new(), self.rejection)
        } else {
            (self.outputs[index].text(payload), 0)
        }
    }
}

struct Decoder<'a> {
    code: &'a [u8],
    pc: usize,
}

impl Decoder<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], Failure> {
        let bytes = self.code.get(self.pc..self.pc + N).ok_or(UNKNOWN)?;
        self.pc += N;
        Ok(bytes.try_into().unwrap())
    }

    fn expect(&mut self, bytes: &[u8]) -> Result<(), Failure> {
        if !self.code[self.pc..].starts_with(bytes) {
            return Err(UNKNOWN);
        }
        self.pc += bytes.len();
        Ok(())
    }

    fn target(&mut self) -> Result<usize, Failure> {
        let rel = i32::from_le_bytes(self.take()?);
        self.pc.checked_add_signed(rel as isize).ok_or(UNKNOWN)
    }

    fn jump(&mut self, opcode: &[u8], target: usize) -> Result<(), Failure> {
        self.expect(opcode)?;
        if self.target()? != target {
            return Err(UNKNOWN);
        }
        Ok(())
    }

    fn select<T>(
        &mut self,
        mut arm: impl FnMut(&mut Self) -> Result<T, Failure>,
    ) -> Result<[T; 2], Failure> {
        self.expect(&[0x58, 0x85, 0xc0, 0x0f])?;
        let [condition] = self.take()?;
        let second = self.target()?;
        let fallthrough = arm(self)?;
        self.expect(&[0xe9])?;
        let finish = self.target()?;
        if self.pc != second {
            return Err(UNKNOWN);
        }
        let taken = arm(self)?;
        if self.pc != finish {
            return Err(UNKNOWN);
        }
        match condition {
            0x84 => Ok([taken, fallthrough]),
            0x85 => Ok([fallthrough, taken]),
            _ => Err(UNKNOWN),
        }
    }

    fn read(&mut self, decimal: usize, invalid: usize) -> Result<u64, Failure> {
        self.jump(&[0xe8], decimal)?;
        let max = if self.code.get(self.pc) == Some(&0x48) {
            self.expect(&[0x48, 0x81, 0xfb])?;
            let bound = i32::from_le_bytes(self.take()?) as u64;
            self.jump(&[0x0f, 0x87], invalid)?;
            bound
        } else {
            u64::MAX
        };
        self.expect(&[0x53])?;
        Ok(max)
    }

    fn literal(&mut self) -> Result<u64, Failure> {
        self.expect(&[0x48, 0xb8])?;
        let n = u64::from_le_bytes(self.take()?);
        self.expect(&[0x50])?;
        Ok(n)
    }

    fn output(&mut self) -> Result<Output, Failure> {
        let tag = self.literal()?;
        if tag > 2 {
            return Err(UNKNOWN);
        }
        let value = if self.code.get(self.pc) == Some(&0xff) {
            self.expect(&[0xff, 0xb5, 0xf8, 0xff, 0xff, 0xff])?;
            Word::Payload
        } else {
            Word::Constant(self.literal()?)
        };
        Ok(Output { tag, value })
    }

    fn decode(mut self) -> Result<Image, Failure> {
        let decimal = self
            .code
            .strip_suffix(wide::READ_DECIMAL)
            .ok_or(UNKNOWN)?
            .len();
        let invalid = decimal
            .checked_sub(10 + wide::TRAP_AND_EXIT.len())
            .ok_or(UNKNOWN)?;
        self.expect(&[0x48, 0x89, 0xe6, 0x31, 0xff, 0xba, 1, 0, 0, 0, 0x31, 0xed])?;
        self.jump(&[0xe8], decimal)?;
        self.expect(&[0x48, 0x81, 0xfb, 0, 0, 0, 0, 0x0f, 0x85])?;
        let bad_entry = self.target()?;
        self.expect(&[0xbd, 4, 0, 0, 0])?;
        let tag_max = self.read(decimal, invalid)?;
        self.expect(&[0xff, 0x34, 0x24])?;
        let payload_max = self.select(|d| d.read(decimal, invalid))?;
        self.jump(&[0xe8], self.pc + 10)?;
        self.expect(&[0xe9])?;
        let print = self.target()?;
        self.expect(&[0x55, 0x48, 0x89, 0xe5, 0x48, 0x81, 0xec, 8, 0, 0, 0])?;
        self.expect(&[
            0xff, 0xb5, 24, 0, 0, 0, 0xff, 0xb5, 16, 0, 0, 0, 0x8f, 0x85, 0xf8, 0xff, 0xff, 0xff,
        ])?;
        let outputs = self.select(Self::output)?;
        self.expect(&[0x58, 0x41, 0x58, 0xc9, 0xc2, 16, 0])?;
        if self.pc != bad_entry {
            return Err(UNKNOWN);
        }
        self.jump(&[0xe9], invalid)?;
        if self.pc != print {
            return Err(UNKNOWN);
        }
        let (digits, write) = wide::PRINT.split_at(34);
        self.expect(digits)?;
        self.expect(&[
            0x41, 0x83, 0xf8, 2, 0x0f, 0x84, 15, 0, 0, 0, 0x48, 0x83, 0xee, 2, 0x41, 0x80, 0xc0,
            48, 0x44, 0x88, 6, 0xc6, 0x46, 1, 32,
        ])?;
        self.jump(write, 0)?;
        if self.pc != invalid {
            return Err(UNKNOWN);
        }
        self.expect(&[0xbd])?;
        let [rejection] = self.take()?;
        self.expect(&[0, 0, 0, 0xe9, 5, 0, 0, 0])?;
        self.expect(wide::TRAP_AND_EXIT)?;
        Ok(Image {
            tag_max,
            payload_max,
            outputs,
            rejection,
        })
    }
}

pub(super) fn check(
    f: &Function,
    elf: &[u8],
    report: &mut Value,
    start: Instant,
    timeout: Duration,
) -> Result<(), Failure> {
    report["protocol"] =
        "one decimal record: 0 <u64 tag> <u64 payload> followed by LF and EOF".into();
    report["certificate_replay"] = "not-run".into();
    report["function"] = json!(f.name);
    report["expression"] = json!({"start":f.body.start,"end":f.body.end});
    let (param, ty) = &f.params[0];
    let Kind::Match(input, arms) = &f.body.kind else {
        return Err(SOURCE);
    };
    let limits = match ty {
        Type::Option(Scalar::U8) => [0, 255],
        Type::Option(Scalar::U64) => [0, u64::MAX],
        Type::Result(Scalar::U8, Scalar::U64) => [255, u64::MAX],
        Type::Result(Scalar::U64, Scalar::U8) => [u64::MAX, 255],
        _ => return Err(SOURCE),
    };
    if !f.requires.is_empty() || !matches!(&input.kind, Kind::Name(n) if n == param) {
        return Err(SOURCE);
    }
    let expected = Image {
        tag_max: 1,
        payload_max: limits,
        outputs: [source(&arms[0])?, source(&arms[1])?],
        rejection: 4,
    };
    let image = Decoder {
        code: load(elf, 32).ok_or(UNKNOWN)?,
        pc: 0,
    }
    .decode()?;
    report["payload_max_by_tag"] = json!(limits);
    if start.elapsed() >= timeout {
        return Err((
            "timed-out",
            "translation validation exceeded its time limit",
        ));
    }
    if let Some((tag, payload)) = expected.disagreement(&image) {
        let (output, status) = expected.outcome(tag, payload);
        let (actual, exit) = image.outcome(tag, payload);
        report["input"] = json!([tag, payload]);
        report["expected_exit"] = status.into();
        report["exit"] = exit.into();
        report["expected"] = output.into();
        report["actual"] = actual.into();
        if status == 0 && exit == 0 {
            let expr = &arms[tag as usize].body;
            report["expression"] = json!({"start":expr.start,"end":expr.end});
        }
        return Err(("failed", "tagged output or exit status differs from source"));
    }
    report["inputs_checked"] = "340282366920938463463374607431768211456".into();
    Ok(())
}
