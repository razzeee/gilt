use crate::syntax::Type;

#[derive(Clone, Copy)]
pub(super) struct Label(usize);

pub(super) const TRAP: Label = Label(0);
pub(super) const INVALID: Label = Label(1);
pub(super) const NEXT: Label = Label(2);
const READ: Label = Label(3);
const BYTE: Label = Label(4);
const PRINT: Label = Label(5);
const DONE: Label = Label(6);

pub(super) const OVERFLOW: u8 = 0;
pub(super) const BELOW: u8 = 2;
pub(super) const ABOVE_EQUAL: u8 = 3;
pub(super) const EQUAL: u8 = 4;
pub(super) const UNEQUAL: u8 = 5;
pub(super) const BELOW_EQUAL: u8 = 6;
pub(super) const ABOVE: u8 = 7;
pub(super) const LESS: u8 = 12;
pub(super) const GREATER_EQUAL: u8 = 13;
pub(super) const LESS_EQUAL: u8 = 14;
pub(super) const GREATER: u8 = 15;

pub(super) struct Code {
    bytes: Vec<u8>,
    labels: Vec<Option<usize>>,
    branches: Vec<(usize, Label)>,
}

impl Code {
    pub fn new() -> Self {
        let mut code = Self {
            bytes: Vec::new(),
            labels: vec![None; DONE.0 + 1],
            branches: Vec::new(),
        };
        code.mark(NEXT);
        code.call(READ);
        code.branch(BELOW, DONE);
        code.emit(&[0x45, 0x85, 0xc9]);
        code.branch(UNEQUAL, INVALID);
        code
    }

    pub fn emit(&mut self, bytes: &[u8]) {
        self.bytes.extend(bytes);
    }

    pub fn label(&mut self) -> Label {
        self.labels.push(None);
        Label(self.labels.len() - 1)
    }

    pub fn mark(&mut self, label: Label) {
        self.labels[label.0] = Some(self.bytes.len());
    }

    fn relative(&mut self, label: Label) {
        self.branches.push((self.bytes.len(), label));
        self.emit(&[0; 4]);
    }

    pub fn branch(&mut self, condition: u8, target: Label) {
        self.emit(&[0x0f, 0x80 + condition]);
        self.relative(target);
    }

    pub fn jump(&mut self, target: Label) {
        self.emit(&[0xe9]);
        self.relative(target);
    }

    pub fn call(&mut self, target: Label) {
        self.emit(&[0xe8]);
        self.relative(target);
    }

    pub fn compare(&mut self, value: u64) {
        self.emit(&[0x48, 0xb9]);
        self.emit(&value.to_le_bytes());
        self.emit(&[0x48, 0x39, 0xc8]);
    }

    pub fn argument(&mut self, ty: Type) {
        if let Some([(_, zero), (_, one)]) = ty.cases() {
            let first = self.label();
            let done = self.label();
            self.read(0, 1);
            self.emit(&[0x50, 0x48, 0x85, 0xc0]);
            self.branch(EQUAL, first);
            self.payload(one);
            self.jump(done);
            self.mark(first);
            self.payload(zero);
            self.mark(done);
        } else {
            self.payload(Some(ty));
        }
        self.emit(&[0x50]);
    }

    fn payload(&mut self, ty: Option<Type>) {
        self.read(ty.map_or(0, super::minimum), ty.map_or(0, super::maximum));
    }

    fn read(&mut self, min: i64, max: u64) {
        self.call(READ);
        self.branch(BELOW, INVALID);
        self.emit(&[0x45, 0x85, 0xc9]);
        if min == 0 {
            self.branch(UNEQUAL, INVALID);
        } else {
            let positive = self.label();
            let done = self.label();
            self.branch(EQUAL, positive);
            self.compare(min.unsigned_abs());
            self.branch(ABOVE, INVALID);
            self.emit(&[0x48, 0xf7, 0xd8]);
            self.jump(done);
            self.mark(positive);
            self.compare(max);
            self.branch(ABOVE, INVALID);
            self.mark(done);
            return;
        }
        if max != u64::MAX {
            self.compare(max);
            self.branch(ABOVE, INVALID);
        }
    }

    pub fn print(&mut self, ty: Type) {
        self.emit(&[0x45, 0x31, 0xc9]);
        let unsigned = self.label();
        let signed = if let Some(cases) = ty.cases() {
            self.emit(&[0x45, 0x8d, 0x50, b'0']);
            match cases.map(|(_, payload)| payload.is_some_and(Type::is_signed)) {
                [false, false] => false,
                [true, true] => true,
                [first, _] => {
                    self.emit(&[0x4d, 0x85, 0xc0]);
                    self.branch(if first { UNEQUAL } else { EQUAL }, unsigned);
                    true
                }
            }
        } else {
            self.emit(&[0x45, 0x31, 0xd2]);
            ty.is_signed()
        };
        if signed {
            self.emit(&[0x48, 0x85, 0xc0, 0x41, 0x0f, 0x98, 0xc1]);
        }
        self.mark(unsigned);
        self.call(PRINT);
    }

    fn input(&mut self) {
        self.mark(BYTE);
        self.emit(&[0x50, 0x31, 0xc0, 0x31, 0xff, 0x48, 0x89, 0xe6]);
        self.emit(&[0xba, 1, 0, 0, 0, 0x0f, 0x05, 0x85, 0xc0]);
        self.branch(LESS, INVALID);
        self.emit(&[
            0x5a, 0x0f, 0xb6, 0xd2, 0xb8, 0xff, 0xff, 0xff, 0xff, 0x0f, 0x45, 0xc2, 0xc3,
        ]);

        let eof = self.label();
        let sign = self.label();
        let digit = self.label();
        let advance = self.label();
        let end = self.label();
        self.mark(READ);
        self.call(BYTE);
        self.emit(&[0x83, 0xf8, 0xff]);
        self.branch(EQUAL, eof);
        self.emit(&[0x83, 0xf8, 32]);
        self.branch(EQUAL, READ);
        self.emit(&[0x83, 0xf8, 9]);
        self.branch(BELOW, sign);
        self.emit(&[0x83, 0xf8, 13]);
        self.branch(BELOW_EQUAL, READ);
        self.mark(sign);
        self.emit(&[0x45, 0x31, 0xc0, 0x45, 0x31, 0xc9]);
        self.emit(&[0x83, 0xf8, b'-', 0x41, 0x0f, 0x94, 0xc1]);
        self.branch(EQUAL, advance);
        self.emit(&[0x83, 0xf8, b'+']);
        self.branch(UNEQUAL, digit);
        self.mark(advance);
        self.call(BYTE);
        self.mark(digit);
        self.emit(&[0x83, 0xe8, b'0', 0x83, 0xf8, 9]);
        self.branch(ABOVE, INVALID);
        self.emit(&[
            0x89, 0xc7, 0x4c, 0x89, 0xc0, 0xb9, 10, 0, 0, 0, 0x48, 0xf7, 0xe1,
        ]);
        self.branch(OVERFLOW, INVALID);
        self.emit(&[0x48, 0x01, 0xf8]);
        self.branch(BELOW, INVALID);
        self.emit(&[0x49, 0x89, 0xc0]);
        self.call(BYTE);
        self.emit(&[0x83, 0xf8, 0xff]);
        self.branch(EQUAL, end);
        self.emit(&[0x83, 0xf8, 32]);
        self.branch(EQUAL, end);
        self.emit(&[0x83, 0xf8, 9]);
        self.branch(BELOW, INVALID);
        self.emit(&[0x83, 0xf8, 13]);
        self.branch(ABOVE, digit);
        self.mark(end);
        self.emit(&[0x4c, 0x89, 0xc0, 0xf8, 0xc3]);
        self.mark(eof);
        self.emit(&[0xf9, 0xc3]);
    }

    fn output(&mut self) {
        let digits = self.label();
        let write = self.label();
        self.mark(PRINT);
        self.emit(&[0x48, 0x8d, 0x74, 0x24, 0xff, 0xc6, 0x06, b'\n']);
        self.emit(&[0xb9, 10, 0, 0, 0, 0x45, 0x85, 0xc9]);
        self.branch(EQUAL, digits);
        self.emit(&[0x48, 0xf7, 0xd8]);
        self.mark(digits);
        self.emit(&[0x31, 0xd2, 0x48, 0xf7, 0xf1, 0x80, 0xc2, b'0']);
        self.emit(&[0x48, 0xff, 0xce, 0x88, 0x16, 0x48, 0x85, 0xc0]);
        self.branch(UNEQUAL, digits);
        self.emit(&[0x45, 0x85, 0xc9]);
        self.branch(EQUAL, write);
        self.emit(&[0x48, 0xff, 0xce, 0xc6, 0x06, b'-']);
        self.mark(write);
        let flush = self.label();
        self.emit(&[0x45, 0x85, 0xd2]);
        self.branch(EQUAL, flush);
        self.emit(&[0x48, 0x83, 0xee, 2, 0x44, 0x88, 0x16, 0xc6, 0x46, 1, b' ']);
        self.mark(flush);
        self.emit(&[0x48, 0x89, 0xe2, 0x48, 0x29, 0xf2]);
        self.emit(&[0xb8, 1, 0, 0, 0, 0x89, 0xc7, 0x0f, 0x05, 0x48, 0x39, 0xd0]);
        self.branch(UNEQUAL, INVALID);
        self.emit(&[0xc3]);
    }

    pub fn finish(mut self) -> Result<Vec<u8>, String> {
        self.jump(INVALID);
        self.input();
        self.output();
        for (label, status) in [(DONE, 0), (TRAP, 3), (INVALID, 4)] {
            self.mark(label);
            self.emit(&[0xbf, status, 0, 0, 0, 0xb8, 60, 0, 0, 0, 0x0f, 0x05]);
        }
        for (at, label) in self.branches {
            let target = self.labels[label.0].ok_or("direct: missing branch target")?;
            let offset = i32::try_from(target as i64 - at as i64 - 4)
                .map_err(|_| "direct: branch out of range")?;
            self.bytes[at..at + 4].copy_from_slice(&offset.to_le_bytes());
        }
        let base = 0x400000u64;
        let size = 120 + self.bytes.len() as u64;
        let mut image = b"\x7fELF\x02\x01\x01".to_vec();
        image.resize(16, 0);
        image.extend([2, 0, 62, 0, 1, 0, 0, 0]);
        image.extend((base + 120).to_le_bytes());
        image.extend(64u64.to_le_bytes());
        image.resize(52, 0);
        image.extend([64, 0, 56, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
        image.extend([1, 0, 0, 0, 5, 0, 0, 0]);
        image.extend(
            [0, base, base, size, size, 4096]
                .into_iter()
                .flat_map(u64::to_le_bytes),
        );
        image.extend(self.bytes);
        Ok(image)
    }
}
