use gilt::{
    ir::{Arithmetic, ByteExpr, ByteFunction, ByteOp},
    profile,
    syntax::Program,
};
use std::{collections::BTreeMap, fs, path::Path};

mod windows;
pub(super) use windows::windows_console;

pub(super) fn emit(
    program: &Program,
    path: &Path,
    target: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let [function] = program.functions.as_slice() else {
        return Err(format!("{target} requires one byte function").into());
    };
    let function = ByteFunction::lower(function)
        .filter(|_| function.requires.is_empty())
        .ok_or_else(|| {
            format!(
                "{target} requires a unary u8 function with only arithmetic and no preconditions"
            )
        })?;
    let darwin = target == "macos-arm64";
    let code = runner(&function.body, darwin).map_err(|e| format!("{target} {e}"))?;
    let bytes = if darwin {
        super::macos::executable(code)
    } else {
        elf(code)
    };
    profile::count("native.binary_bytes", bytes.len());
    fs::write(path, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

fn elf(code: Vec<u32>) -> Vec<u8> {
    let base = 0x400000u64;
    let entry = 64 + 56;
    let size = entry + 4 * code.len() as u64;
    let mut image = b"\x7fELF\x02\x01\x01".to_vec();
    image.resize(16, 0);
    image.extend(2u16.to_le_bytes());
    image.extend(183u16.to_le_bytes());
    image.extend(1u32.to_le_bytes());
    image.extend((base + entry).to_le_bytes());
    image.extend(64u64.to_le_bytes());
    image.resize(52, 0);
    image.extend(
        [64u16, 56, 1, 0, 0, 0]
            .into_iter()
            .flat_map(u16::to_le_bytes),
    );
    image.extend(1u32.to_le_bytes());
    image.extend(5u32.to_le_bytes());
    image.extend(
        [0, base, base, size, size, 65536]
            .into_iter()
            .flat_map(u64::to_le_bytes),
    );
    image.extend(code.into_iter().flat_map(u32::to_le_bytes));
    image
}

#[derive(Default)]
struct Code {
    darwin: bool,
    words: Vec<u32>,
    labels: BTreeMap<&'static str, usize>,
    branches: Vec<(usize, &'static str)>,
}

const EQ: u32 = 0;
const NE: u32 = 1;
const LO: u32 = 3;
const HI: u32 = 8;
const LS: u32 = 9;
const ALWAYS: u32 = 14;
const SP: u32 = 31;
const VALUE: u32 = 3;
const INPUT: u32 = 10;
const LEFT: u32 = 11;
const QUOTIENT: u32 = 9;

impl Code {
    fn label(&mut self, name: &'static str) {
        self.labels.insert(name, self.words.len());
    }

    fn branch(&mut self, condition: u32, name: &'static str) {
        self.branches.push((self.words.len(), name));
        self.words.push(0x54000000 | condition);
    }

    fn finish(mut self) -> Result<Vec<u32>, &'static str> {
        for (at, target) in self.branches {
            let delta = self.labels[target] as i64 - at as i64;
            if !(-262144..262144).contains(&delta) {
                return Err("function exceeds branch range");
            }
            self.words[at] |= (delta as u32 & 0x7ffff) << 5;
        }
        Ok(self.words)
    }

    fn mov(&mut self, reg: u32, value: u32) {
        self.words.push(0xd2800000 | value << 5 | reg);
    }

    fn cmp(&mut self, reg: u32, value: u32) {
        self.words.push(0xf100001f | value << 10 | reg << 5);
    }

    fn add(&mut self, dst: u32, src: u32, value: u32) {
        self.words.push(0x91000000 | value << 10 | src << 5 | dst);
    }

    fn sub(&mut self, dst: u32, src: u32, value: u32) {
        self.words.push(0xd1000000 | value << 10 | src << 5 | dst);
    }

    fn syscall(&mut self, linux: u32, darwin: u32, arg: u32) {
        self.mov(0, arg);
        if self.darwin {
            self.mov(16, darwin);
            self.words.push(0xd4001001);
            self.branch(2, "error");
        } else {
            self.mov(8, linux);
            self.words.push(0xd4000001);
        }
    }

    fn udiv(&mut self, dst: u32, dividend: u32, divisor: u32) {
        self.words
            .push(0x9ac00800 | divisor << 16 | dividend << 5 | dst);
    }

    fn msub(&mut self, dst: u32, a: u32, b: u32, from: u32) {
        self.words
            .push(0x9b008000 | b << 16 | from << 10 | a << 5 | dst);
    }

    fn expression(&mut self, expr: &ByteExpr) {
        match &expr.op {
            ByteOp::Argument => self.add(VALUE, INPUT, 0),
            ByteOp::Constant(n) => self.mov(VALUE, u32::from(*n)),
            ByteOp::Checked(op, left, right) => {
                self.expression(left);
                self.words.push(0xf81f0fe0 | VALUE);
                self.expression(right);
                self.words.push(0xf84107e0 | LEFT);
                match op {
                    Arithmetic::Divide | Arithmetic::Remainder => {
                        self.cmp(VALUE, 0);
                        self.branch(EQ, "error");
                        if matches!(op, Arithmetic::Divide) {
                            self.udiv(VALUE, LEFT, VALUE);
                        } else {
                            self.udiv(QUOTIENT, LEFT, VALUE);
                            self.msub(VALUE, QUOTIENT, VALUE, LEFT);
                        }
                    }
                    _ => {
                        let opcode = match op {
                            Arithmetic::Add => 0x8b000000,
                            Arithmetic::Subtract => 0xcb000000,
                            Arithmetic::Multiply => 0x9b007c00,
                            _ => unreachable!(),
                        };
                        self.words.push(opcode | VALUE << 16 | LEFT << 5 | VALUE);
                        self.cmp(VALUE, 255);
                        self.branch(HI, "error");
                    }
                }
            }
        }
    }
}

fn runner(body: &ByteExpr, darwin: bool) -> Result<Vec<u32>, &'static str> {
    const TOKEN: u32 = 4;
    const ARGUMENT: u32 = 5;
    const TEN: u32 = 6;
    const CHAR: u32 = 7;
    let mut code = Code {
        darwin,
        ..Code::default()
    };
    code.sub(SP, SP, 16);
    code.mov(TEN, 10);
    code.label("entry");
    code.mov(ARGUMENT, 0);
    code.label("number");
    code.mov(VALUE, 0);
    code.mov(TOKEN, 0);
    code.label("read");
    code.add(1, SP, 0);
    code.mov(2, 1);
    code.syscall(63, 3, 0);
    code.cmp(0, 1);
    code.branch(HI, "error");
    code.branch(LO, "delimiter");
    code.words.push(0x394003e7);
    code.cmp(CHAR, 32);
    code.branch(EQ, "delimiter");
    code.cmp(CHAR, 9);
    code.branch(LO, "error");
    code.cmp(CHAR, 13);
    code.branch(LS, "delimiter");
    code.cmp(CHAR, 43);
    code.branch(NE, "digit");
    code.cmp(TOKEN, 0);
    code.branch(NE, "error");
    code.mov(TOKEN, 1);
    code.branch(ALWAYS, "read");
    code.label("digit");
    code.sub(CHAR, CHAR, 48);
    code.cmp(CHAR, 9);
    code.branch(HI, "error");
    code.words.push(0x9b061c63);
    code.cmp(VALUE, 255);
    code.branch(HI, "error");
    code.mov(TOKEN, 2);
    code.branch(ALWAYS, "read");
    code.label("delimiter");
    code.cmp(TOKEN, 1);
    code.branch(EQ, "error");
    code.branch(HI, "dispatch");
    code.cmp(0, 0);
    code.branch(NE, "read");
    code.cmp(ARGUMENT, 0);
    code.branch(NE, "error");
    code.syscall(93, 1, 0);
    code.label("error");
    code.syscall(93, 1, 4);
    code.label("dispatch");
    code.cmp(ARGUMENT, 0);
    code.branch(NE, "answer");
    code.cmp(VALUE, 0);
    code.branch(NE, "error");
    code.mov(ARGUMENT, 1);
    code.branch(ALWAYS, "number");
    code.label("answer");
    code.add(INPUT, VALUE, 0);
    code.expression(body);
    code.add(1, SP, 15);
    code.words.push(0x39000026);
    code.mov(2, 1);
    code.label("decimal");
    code.udiv(QUOTIENT, VALUE, TEN);
    code.msub(CHAR, QUOTIENT, TEN, VALUE);
    code.add(CHAR, CHAR, 48);
    code.sub(1, 1, 1);
    code.words.push(0x39000027);
    code.add(2, 2, 1);
    code.add(VALUE, QUOTIENT, 0);
    code.cmp(VALUE, 0);
    code.branch(NE, "decimal");
    code.syscall(64, 4, 1);
    code.words.push(0xeb02001f);
    code.branch(NE, "error");
    code.branch(ALWAYS, "entry");
    code.finish()
}
