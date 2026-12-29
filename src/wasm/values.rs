use super::{Code, Expr, Program, Type, check, constant, extend, local, trap_if, ty, uint};
use gilt::syntax::RecordExpr;
use num_traits::ToPrimitive;
use std::collections::BTreeMap;

pub(super) fn validate(p: &Program) -> Result<(), String> {
    if let Some(expr) = gilt::engine::unsupported_float_conversion(p)
        && let super::Kind::Convert(to, _, input) = &expr.kind
    {
        return Err(format!(
            "Wasm export does not support conversion from `{}` to `{to}` at bytes {}..{}",
            input.ty.unwrap(),
            expr.start,
            expr.end
        ));
    }
    if p.first_string.is_some() {
        for f in &p.functions {
            if matches!(f.name.as_str(), "memory" | "gilt_release") {
                return Err(format!("Wasm string export reserves `{}`", f.name));
            }
        }
        if p.records
            .iter()
            .any(|r| r.fields.iter().any(|f| f.value == Type::String))
            || p.enums
                .iter()
                .any(|e| e.variants.iter().any(|v| v.payload == Some(Type::String)))
        {
            return Err("Wasm does not support nested `string` fields".into());
        }
    }
    if let Some(r) = p.records.iter().find(|r| r.fields.is_empty()) {
        return Err(format!(
            "Wasm export does not support empty record `{}`",
            r.name
        ));
    }
    for t in (0..p.records.len())
        .map(Type::Record)
        .chain((0..p.enums.len()).map(Type::Enum))
    {
        if layout(p, t).len() > 1000 {
            return Err(format!("Wasm type `{}` exceeds 1000 slots", p.type_name(t)));
        }
    }
    for f in &p.functions {
        if f.decreases.is_some()
            && (matches!(f.returns, Type::Record(_))
                || f.params.iter().any(|(_, t)| matches!(t, Type::Record(_))))
        {
            return Err(format!(
                "Wasm tail call `{}` requires scalar inputs and result",
                f.name
            ));
        }
    }
    Ok(())
}

pub(super) fn layout(p: &Program, t: Type) -> Vec<u8> {
    fn append(p: &Program, t: Type, out: &mut Vec<u8>) {
        match t {
            Type::Record(i) => {
                for f in &p.records[i].fields {
                    append(p, f.value, out);
                    if out.len() > 1000 {
                        break;
                    }
                }
            }
            Type::Enum(i) => {
                out.push(0x7f);
                for t in p.enums[i].variants.iter().filter_map(|v| v.payload) {
                    append(p, t, out);
                    if out.len() > 1000 {
                        break;
                    }
                }
            }
            Type::String => out.extend([0x7f, 0x7f]),
            Type::Option(_) | Type::Result(..) => out.extend([0x7f, ty(t)]),
            _ => out.push(ty(t)),
        }
    }
    let mut out = Vec::new();
    append(p, t, &mut out);
    out
}

pub(super) fn validate_input(p: &Program, out: &mut Vec<u8>, mut input_slot: usize, t: Type) {
    if let Type::Record(i) = t {
        for field in &p.records[i].fields {
            validate_input(p, out, input_slot, field.value);
            input_slot += layout(p, field.value).len();
        }
    } else if let Type::Enum(id) = t {
        let variants = &p.enums[id].variants;
        local(out, input_slot);
        constant(out, false, variants.len() as u64);
        out.extend([0x4f, 0x04, 0x40, 0x00, 0x0b]);
        let mut slot = input_slot + 1;
        for variant in variants {
            if let Some(payload) = variant.payload {
                local(out, input_slot);
                constant(out, false, variant.tag as u64);
                out.extend([0x46, 0x04, 0x40]);
                validate_input(p, out, slot, payload);
                out.push(0x05);
                for s in layout(p, payload) {
                    check(out, slot, s == 0x7e, None);
                    slot += 1;
                }
                out.push(0x0b);
            }
        }
    } else if let Some([(_, a), (_, b)]) = t.cases() {
        check(out, input_slot, false, Some(Type::Bool));
        local(out, input_slot);
        out.extend([0x04, 0x40]);
        check(out, input_slot + 1, ty(t) == 0x7e, b);
        out.push(0x05);
        check(out, input_slot + 1, ty(t) == 0x7e, a);
        out.push(0x0b);
    } else {
        check(out, input_slot, ty(t) == 0x7e, Some(t));
    }
}

impl Code<'_> {
    fn save_i64(&mut self, out: &mut Vec<u8>) -> usize {
        let slot = self.params + self.locals.len();
        self.locals.push(0x7e);
        out.push(0x21);
        uint(out, slot);
        slot
    }

    pub(super) fn check_conversion(&mut self, out: &mut Vec<u8>, from: Type, to: Type) {
        let value = self.save_i64(out);
        if from.minimum() < to.minimum() {
            local(out, value);
            constant(out, true, to.minimum().to_i64().unwrap() as u64);
            out.push(0x53);
            trap_if(out);
        }
        if from.maximum() > to.maximum() {
            local(out, value);
            constant(out, true, to.maximum().unwrap().to_u64().unwrap());
            out.push(if from.is_signed() { 0x55 } else { 0x56 });
            trap_if(out);
        }
        local(out, value);
    }

    fn signed_arithmetic(
        &mut self,
        out: &mut Vec<u8>,
        op: &str,
        left: usize,
        right: usize,
        t: Type,
    ) {
        local(out, left);
        extend(out, t);
        local(out, right);
        extend(out, t);
        out.push(match op {
            "+" => 0x7c,
            "-" => 0x7d,
            "*" => 0x7e,
            "/" => 0x7f,
            _ => unreachable!(),
        });
        let result = self.save_i64(out);
        if t != Type::I64 {
            check(out, result, true, Some(t));
            local(out, result);
            out.push(0xa7);
            return;
        }
        if op == "*" {
            local(out, right);
            out.extend([0x50, 0x04, 0x40, 0x05]);
            local(out, result);
            local(out, right);
            out.push(0x7f);
            local(out, left);
            out.push(0x52);
            trap_if(out);
            out.push(0x0b);
        } else {
            local(out, result);
            local(out, left);
            out.push(0x85);
            local(out, if op == "+" { result } else { left });
            local(out, right);
            out.extend([0x85, 0x83]);
            constant(out, true, 0);
            out.push(0x53);
            trap_if(out);
        }
        local(out, result);
    }

    pub(super) fn arithmetic(&mut self, out: &mut Vec<u8>, op: &str, a: &Expr, b: &Expr) {
        let left = self.save(out, a);
        let right = self.save(out, b);
        let t = a.ty.unwrap();
        if t.is_signed() {
            return self.signed_arithmetic(out, op, left, right, t);
        }
        let wide = t == Type::U64;
        let max = t.maximum().unwrap().to_u64().unwrap();
        let opcode = match op {
            "-" => {
                local(out, right);
                local(out, left);
                [0x6b, 0x7d]
            }
            "+" => {
                local(out, left);
                constant(out, wide, max);
                local(out, right);
                out.push(if wide { 0x7d } else { 0x6b });
                [0x6a, 0x7c]
            }
            "*" => {
                local(out, right);
                out.extend([if wide { 0x50 } else { 0x45 }, 0x04, 0x40, 0x05]);
                local(out, left);
                constant(out, wide, max);
                local(out, right);
                out.push(if wide { 0x80 } else { 0x6e });
                [0x6c, 0x7e]
            }
            _ => unreachable!(),
        };
        out.extend([if wide { 0x56 } else { 0x4b }, 0x04, 0x40, 0x00, 0x0b]);
        if op == "*" {
            out.push(0x0b);
        }
        local(out, left);
        local(out, right);
        out.push(opcode[usize::from(wide)]);
    }

    pub(super) fn save(&mut self, out: &mut Vec<u8>, expr: &Expr) -> usize {
        self.emit(out, expr);
        let slot = self.params + self.locals.len();
        self.locals.extend(layout(self.program, expr.ty.unwrap()));
        for i in (slot..self.params + self.locals.len()).rev() {
            out.push(0x21);
            uint(out, i);
        }
        slot
    }

    pub(super) fn load(&self, out: &mut Vec<u8>, slot: usize, t: Type) {
        for i in slot..slot + layout(self.program, t).len() {
            local(out, i);
        }
    }

    pub(super) fn record(&mut self, out: &mut Vec<u8>, record: &RecordExpr) {
        let fields = record
            .fields
            .iter()
            .map(|f| (&f.name, self.save(out, &f.value)))
            .collect::<BTreeMap<_, _>>();
        let mut base = record.base.as_ref().map_or(0, |expr| self.save(out, expr));
        for field in &self.program.records[record.id].fields {
            self.load(out, *fields.get(&field.name).unwrap_or(&base), field.value);
            base += layout(self.program, field.value).len();
        }
    }
}
