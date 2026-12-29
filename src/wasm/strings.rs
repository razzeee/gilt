use super::{Program, Type, blob, constant, layout, local, trap_if, uint};

#[cfg(test)]
mod tests;

const LIMIT: usize = 1 << 20;
const SLOTS: usize = 8;
const SCRATCH: usize = (1 + SLOTS) * LIMIT;
pub(super) const LITERALS: usize = SCRATCH + LIMIT;
const I: u8 = 0x7f;
const L: u8 = 0x7e;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Helper {
    Own,
    Release,
    Scan,
    Join,
    Slice,
    Equal,
}

use Helper::*;

pub(super) const HELPERS: &[Helper] = &[Own, Release, Scan, Join, Slice, Equal];

fn number(out: &mut Vec<u8>, value: usize) {
    constant(out, false, value as u64);
}

impl Helper {
    fn index(self, base: usize) -> usize {
        base + HELPERS.iter().position(|&h| h == self).unwrap()
    }

    pub(super) fn call(self, out: &mut Vec<u8>, base: usize) {
        out.push(0x10);
        uint(out, self.index(base));
    }

    fn signature(self) -> (&'static [u8], &'static [u8], usize) {
        match self {
            Own => (&[I, I], &[I, I], 2),
            Release => (&[I], &[], 1),
            Scan => (&[I, I, L], &[I, I], 4),
            Join => (&[I, I, I, I], &[I, I], 2),
            Slice => (&[I, I, L, L], &[I, I], 1),
            Equal => (&[I, I, I, I], &[I], 0),
        }
    }

    fn emit(self, out: &mut Vec<u8>, base: usize) {
        match self {
            Scan => scan(out),
            Join => join(out),
            Slice => slice(out, base),
            Equal => equal(out),
            Own => {
                local(out, 1);
                number(out, LIMIT);
                out.push(0x4b);
                trap_if(out);
                out.extend([0x23, 0, 0x45]);
                trap_if(out);
                out.extend([0x23, 0, 0x68, 0x22, 2]);
                number(out, 1);
                out.push(0x6a);
                number(out, LIMIT);
                out.extend([0x6c, 0x22, 3]);
                local(out, 0);
                local(out, 1);
                out.extend([0xfc, 10, 0, 0]);
                out.extend([0x23, 0, 0x41, 1, 0x20, 2, 0x74, 0x73, 0x24, 0]);
                local(out, 3);
                local(out, 1);
            }
            Release => {
                local(out, 0);
                number(out, LIMIT);
                out.push(0x70);
                trap_if(out);
                local(out, 0);
                number(out, 1);
                out.push(0x6b);
                number(out, SLOTS * LIMIT);
                out.push(0x4f);
                trap_if(out);
                number(out, 1);
                local(out, 0);
                number(out, LIMIT);
                out.extend([0x6e, 0x41, 1, 0x6b, 0x74, 0x22, 1, 0x23, 0, 0x71]);
                trap_if(out);
                out.extend([0x23, 0, 0x20, 1, 0x72, 0x24, 0]);
            }
        }
    }
}

fn join(out: &mut Vec<u8>) {
    let (left, a, right, b, size, dest) = (0, 1, 2, 3, 4, 5);
    local(out, a);
    out.push(0xad);
    local(out, b);
    out.extend([0xad, 0x7c]);
    number(out, LITERALS);
    out.extend([0x23, 1, 0x6b, 0xad, 0x56]);
    trap_if(out);
    local(out, a);
    local(out, b);
    out.extend([0x6a, 0x21, size as u8]);
    out.extend([0x23, 1, 0x22, dest as u8]);
    local(out, left);
    local(out, a);
    out.extend([0xfc, 10, 0, 0]);
    local(out, dest);
    local(out, a);
    out.push(0x6a);
    local(out, right);
    local(out, b);
    out.extend([0xfc, 10, 0, 0]);
    local(out, dest);
    local(out, size);
    out.extend([0x6a, 0x24, 1]);
    local(out, dest);
    local(out, size);
}

fn slice(out: &mut Vec<u8>, base: usize) {
    let (ptr, end, start, count, first) = (0, 1, 2, 3, 4);
    local(out, ptr);
    local(out, end);
    out.extend([0x6a, 0x21, end as u8]);
    for (from, n) in [(ptr, start), (first, count)] {
        local(out, from);
        local(out, end);
        local(out, n);
        Scan.call(out, base);
        out.push(0xad);
        local(out, n);
        out.push(0x52);
        trap_if(out);
        if n == start {
            out.extend([0x22, first as u8]);
        }
    }
    local(out, first);
    out.extend([0x6b, 0x41, 0, 0x41, 0]);
    Join.call(out, base);
}

fn equal(out: &mut Vec<u8>) {
    local(out, 1);
    local(out, 3);
    out.extend([0x47, 0x04, 0x40, 0x41, 0, 0x0f, 0x0b]);
    out.extend([0x02, 0x40, 0x03, 0x40]);
    local(out, 1);
    out.extend([0x45, 0x0d, 1]);
    local(out, 1);
    out.extend([0x41, 1, 0x6b, 0x21, 1]);
    for ptr in [0, 2] {
        local(out, ptr);
        local(out, 1);
        out.extend([0x6a, 0x2d, 0, 0]);
    }
    out.extend([
        0x47, 0x04, 0x40, 0x41, 0, 0x0f, 0x0b, 0x0c, 0, 0x0b, 0x0b, 0x41, 1,
    ]);
}

fn scan(out: &mut Vec<u8>) {
    let (ptr, end, max, count, lead, width, second) = (0, 1, 2, 3, 4, 5, 6);
    out.extend([0x02, 0x40, 0x03, 0x40]);
    local(out, ptr);
    local(out, end);
    out.extend([0x46, 0x0d, 1]);
    local(out, count);
    out.push(0xad);
    local(out, max);
    out.extend([0x51, 0x0d, 1]);
    local(out, ptr);
    out.extend([0x2d, 0, 0, 0x21, lead as u8]);
    local(out, lead);
    number(out, 0x80);
    out.push(0x4f);
    local(out, lead);
    number(out, 0xc2);
    out.extend([0x49, 0x71]);
    local(out, lead);
    number(out, 0xf4);
    out.extend([0x4b, 0x72]);
    trap_if(out);
    number(out, 1);
    for min in [0xc2, 0xe0, 0xf0] {
        local(out, lead);
        number(out, min);
        out.extend([0x4f, 0x6a]);
    }
    out.extend([0x22, width as u8]);
    local(out, end);
    local(out, ptr);
    out.extend([0x6b, 0x4b]);
    trap_if(out);
    for offset in 1..=3 {
        local(out, width);
        number(out, offset);
        out.extend([0x4b, 0x04, 0x40]);
        local(out, ptr);
        out.extend([0x2d, 0, offset as u8]);
        if offset == 1 {
            out.extend([0x22, second as u8]);
        }
        number(out, 0x80);
        out.push(0x6b);
        number(out, 0x40);
        out.push(0x4f);
        trap_if(out);
        if offset == 1 {
            for (prefix, threshold, invalid) in [
                (0xe0, 0xa0, 0x49),
                (0xed, 0xa0, 0x4f),
                (0xf0, 0x90, 0x49),
                (0xf4, 0x90, 0x4f),
            ] {
                local(out, lead);
                number(out, prefix);
                out.push(0x46);
                local(out, second);
                number(out, threshold);
                out.extend([invalid, 0x71]);
                trap_if(out);
            }
        }
        out.push(0x0b);
    }
    local(out, ptr);
    local(out, width);
    out.extend([0x6a, 0x21, ptr as u8]);
    local(out, count);
    out.extend([0x41, 1, 0x6a, 0x21, count as u8, 0x0c, 0, 0x0b, 0x0b]);
    local(out, ptr);
    local(out, count);
}

pub(super) fn append(p: &Program, first_type: usize, sections: &mut [Vec<u8>; 4]) {
    let [types, functions, exports, code] = sections;
    let base = p.functions.len();
    blob(exports, b"memory");
    exports.extend([2, 0]);
    blob(exports, b"gilt_release");
    exports.push(0);
    uint(exports, Release.index(base));
    for &helper in HELPERS {
        let (params, results, locals) = helper.signature();
        types.push(0x60);
        blob(types, params);
        blob(types, results);
        uint(functions, helper.index(first_type));
        let mut body = vec![1, locals as u8, I];
        helper.emit(&mut body, base);
        body.push(0x0b);
        blob(code, &body);
    }
    for (i, f) in p.functions.iter().enumerate() {
        uint(functions, i);
        let mut body = vec![0];
        number(&mut body, SCRATCH);
        body.extend([0x24, 1]);
        let mut slot = 0;
        for (_, t) in &f.params {
            if *t == Type::String {
                local(&mut body, slot);
                body.push(0xad);
                local(&mut body, slot + 1);
                body.extend([0xad, 0x7c]);
                constant(&mut body, true, LIMIT as u64);
                body.push(0x56);
                trap_if(&mut body);
                local(&mut body, slot);
                local(&mut body, slot);
                local(&mut body, slot + 1);
                body.push(0x6a);
                constant(&mut body, true, u64::MAX);
                Scan.call(&mut body, base);
                body.extend([0x1a, 0x1a]);
            }
            for _ in layout(p, *t) {
                local(&mut body, slot);
                slot += 1;
            }
        }
        body.push(0x10);
        uint(&mut body, i);
        if f.returns == Type::String {
            Own.call(&mut body, base);
        }
        body.push(0x0b);
        blob(code, &body);
    }
}

pub(super) fn memory(module: &mut Vec<u8>, bytes: usize) -> Result<(), String> {
    let pages = (LITERALS + bytes).div_ceil(65536);
    if pages >= 65536 {
        return Err("Wasm string literals exceed linear memory".into());
    }
    let mut memory = vec![1, 1];
    uint(&mut memory, pages);
    uint(&mut memory, pages);
    module.push(5);
    blob(module, &memory);
    let mut globals = vec![2];
    for initial in [(1 << SLOTS) - 1, SCRATCH] {
        globals.extend([I, 1]);
        number(&mut globals, initial);
        globals.push(0x0b);
    }
    module.push(6);
    blob(module, &globals);
    Ok(())
}

pub(super) fn data(module: &mut Vec<u8>, literals: &[u8]) {
    let mut data = vec![1, 0];
    number(&mut data, LITERALS);
    data.push(0x0b);
    blob(&mut data, literals);
    module.push(11);
    blob(module, &data);
}
