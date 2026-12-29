use crate::{
    ir::{self, Arithmetic, Comparison},
    syntax::{Expr, Function, Kind, Program, Type},
};
use num_traits::ToPrimitive;

mod code;
use code::*;

pub(super) fn emit(program: &Program) -> Result<Vec<u8>, String> {
    let _emission = crate::profile::span("native.direct_emit");
    if !(1..=256).contains(&program.functions.len()) {
        return Err("direct requires between 1 and 256 entry functions".into());
    }
    let mut code = Code::new();
    let entries: Vec<_> = program.functions.iter().map(|_| code.label()).collect();
    for (index, function) in program.functions.iter().enumerate() {
        if function.decreases.is_some()
            || function.params.len() > 8191
            || function.returns.scalar().is_none()
            || function.params.iter().any(|(_, ty)| ty.scalar().is_none())
        {
            return Err(format!(
                "direct: unsupported signature in {}",
                function.name
            ));
        }
        let next = code.label();
        code.compare(index as u64);
        code.branch(UNEQUAL, next);
        for (_, ty) in &function.params {
            code.read(minimum(*ty), maximum(*ty));
            code.emit(&[0x50]);
        }
        code.call(entries[index]);
        code.print(function.returns.is_signed());
        code.jump(NEXT);
        code.mark(entries[index]);
        code.emit(&[0x55, 0x48, 0x89, 0xe5]);
        let mut body = Body {
            code: &mut code,
            function,
            program,
            entries: &entries,
        };
        body.lower()?;
        code.emit(&[0xc9, 0xc2]);
        code.emit(&((function.params.len() * 8) as u16).to_le_bytes());
        code.mark(next);
    }
    code.finish()
}

fn minimum(ty: Type) -> i64 {
    ty.minimum().to_i64().unwrap()
}

fn maximum(ty: Type) -> u64 {
    ty.maximum().map_or(1, |n| n.to_u64().unwrap())
}

struct Body<'a> {
    code: &'a mut Code,
    function: &'a Function,
    program: &'a Program,
    entries: &'a [Label],
}

impl Body<'_> {
    fn slot(&self, index: usize) -> [u8; 4] {
        (8 * (self.function.params.len() + 1 - index) as u32).to_le_bytes()
    }

    fn lower(&mut self) -> Result<(), String> {
        for condition in &self.function.requires {
            self.expression(condition)?;
            self.code.emit(&[0x48, 0x85, 0xc0]);
            self.code.branch(EQUAL, INVALID);
        }
        self.expression(&self.function.body)
    }

    fn operand_type(&self, expr: &Expr) -> Result<Type, String> {
        match expr.ty {
            Some(Type::Int) => match &expr.kind {
                Kind::Name(name) => self
                    .function
                    .params
                    .iter()
                    .find(|(n, _)| n == name)
                    .map(|(_, ty)| *ty)
                    .ok_or_else(|| self.unsupported(expr)),
                Kind::Number(n) => Ok(if n.to_i64().is_some() {
                    Type::I64
                } else {
                    Type::U64
                }),
                _ => Err(self.unsupported(expr)),
            },
            Some(ty) if ty.scalar().is_some() => Ok(ty),
            _ => Err(self.unsupported(expr)),
        }
    }

    fn unsupported(&self, expr: &Expr) -> String {
        format!(
            "direct: unsupported expression in {} at bytes {}..{}",
            self.function.name, expr.start, expr.end
        )
    }

    fn expression(&mut self, expr: &Expr) -> Result<(), String> {
        let ty = self.operand_type(expr)?;
        match &expr.kind {
            Kind::Number(n) => {
                let bits = n
                    .to_u64()
                    .or_else(|| n.to_i64().map(|x| x as u64))
                    .ok_or_else(|| self.unsupported(expr))?;
                self.code.emit(&[0x48, 0xb8]);
                self.code.emit(&bits.to_le_bytes());
            }
            Kind::Bool(value) => self.code.emit(&[0xb8, u8::from(*value), 0, 0, 0]),
            Kind::Name(name) => {
                let index = self
                    .function
                    .params
                    .iter()
                    .position(|(n, _)| n == name)
                    .ok_or_else(|| self.unsupported(expr))?;
                self.code.emit(&[0x48, 0x8b, 0x85]);
                self.code.emit(&self.slot(index));
            }
            Kind::Call(name, args) => {
                let index = ir::entry(self.program, name).ok_or_else(|| self.unsupported(expr))?;
                let parameters = &self.program.functions[index].params;
                for (arg, (_, parameter)) in args.iter().zip(parameters) {
                    self.expression(arg)?;
                    if arg.ty == Some(Type::Int) {
                        self.check_range(self.operand_type(arg)?.is_signed(), *parameter);
                    }
                    self.code.emit(&[0x50]);
                }
                self.code.call(self.entries[index]);
            }
            Kind::Convert(to, _, value) => {
                self.expression(value)?;
                self.check_range(self.operand_type(value)?.is_signed(), *to);
            }
            Kind::Neg(value) => {
                self.expression(value)?;
                self.negate(ty);
            }
            Kind::Not(value) => {
                self.expression(value)?;
                self.code.emit(&[0x83, 0xf0, 1]);
            }
            Kind::If(test, yes, no) => {
                let otherwise = self.code.label();
                let end = self.code.label();
                self.expression(test)?;
                self.code.emit(&[0x48, 0x85, 0xc0]);
                self.code.branch(EQUAL, otherwise);
                self.expression(yes)?;
                self.code.jump(end);
                self.code.mark(otherwise);
                self.expression(no)?;
                self.code.mark(end);
            }
            Kind::Binary(op, left, right) if op == "&&" || op == "||" => {
                let end = self.code.label();
                self.expression(left)?;
                self.code.emit(&[0x48, 0x85, 0xc0]);
                self.code
                    .branch(if op == "&&" { EQUAL } else { UNEQUAL }, end);
                self.expression(right)?;
                self.code.mark(end);
            }
            Kind::Binary(op, left, right) => {
                self.expression(left)?;
                self.code.emit(&[0x50]);
                self.expression(right)?;
                self.code.emit(&[0x48, 0x89, 0xc1, 0x58]);
                if let Some(cmp) = Comparison::parse(op) {
                    self.compare(
                        cmp,
                        self.operand_type(left)?.is_signed(),
                        self.operand_type(right)?.is_signed(),
                    );
                } else {
                    self.arithmetic(
                        Arithmetic::parse(op).ok_or_else(|| self.unsupported(expr))?,
                        ty,
                    );
                }
            }
            _ => return Err(self.unsupported(expr)),
        }
        Ok(())
    }

    fn arithmetic(&mut self, op: Arithmetic, ty: Type) {
        let signed = ty.is_signed();
        let overflow = match op {
            Arithmetic::Add | Arithmetic::Subtract => {
                let instruction = if matches!(op, Arithmetic::Add) {
                    0x01
                } else {
                    0x29
                };
                self.code.emit(&[0x48, instruction, 0xc8]);
                if signed { OVERFLOW } else { BELOW }
            }
            Arithmetic::Multiply => {
                self.code
                    .emit(&[0x48, 0xf7, if signed { 0xe9 } else { 0xe1 }]);
                OVERFLOW
            }
            Arithmetic::Divide | Arithmetic::Remainder => {
                self.divide(ty, matches!(op, Arithmetic::Remainder));
                return;
            }
        };
        self.code.branch(overflow, TRAP);
        self.check_range(signed, ty);
    }

    fn negate(&mut self, ty: Type) {
        self.code.compare(minimum(ty) as u64);
        self.code.branch(EQUAL, TRAP);
        self.code.emit(&[0x48, 0xf7, 0xd8]);
    }

    fn divide(&mut self, ty: Type, remainder: bool) {
        self.code.emit(&[0x48, 0x85, 0xc9]);
        self.code.branch(EQUAL, TRAP);
        let end = self.code.label();
        if ty.is_signed() {
            let ordinary = self.code.label();
            self.code.emit(&[0x48, 0x83, 0xf9, 0xff]);
            self.code.branch(UNEQUAL, ordinary);
            if remainder {
                self.code.emit(&[0x31, 0xc0]);
            } else {
                self.negate(ty);
            }
            self.code.jump(end);
            self.code.mark(ordinary);
            self.code.emit(&[0x48, 0x99, 0x48, 0xf7, 0xf9]);
        } else {
            self.code.emit(&[0x31, 0xd2, 0x48, 0xf7, 0xf1]);
        }
        if remainder {
            self.code.emit(&[0x48, 0x89, 0xd0]);
        }
        self.code.mark(end);
    }

    fn compare(&mut self, op: Comparison, lhs_signed: bool, rhs_signed: bool) {
        let signed = lhs_signed && rhs_signed;
        let condition = match op {
            Comparison::Equal => EQUAL,
            Comparison::Unequal => UNEQUAL,
            Comparison::Less => {
                if signed {
                    LESS
                } else {
                    BELOW
                }
            }
            Comparison::AtLeast => {
                if signed {
                    GREATER_EQUAL
                } else {
                    ABOVE_EQUAL
                }
            }
            Comparison::AtMost => {
                if signed {
                    LESS_EQUAL
                } else {
                    BELOW_EQUAL
                }
            }
            Comparison::Greater => {
                if signed {
                    GREATER
                } else {
                    ABOVE
                }
            }
        };
        let end = self.code.label();
        if lhs_signed != rhs_signed {
            let nonnegative = self.code.label();
            self.code
                .emit(&[0x48, 0x85, if lhs_signed { 0xc0 } else { 0xc9 }]);
            self.code.branch(GREATER_EQUAL, nonnegative);
            let negative_result = match op {
                Comparison::Equal => false,
                Comparison::Unequal => true,
                Comparison::Less | Comparison::AtMost => lhs_signed,
                Comparison::Greater | Comparison::AtLeast => rhs_signed,
            };
            self.code.emit(&[0xb8, u8::from(negative_result), 0, 0, 0]);
            self.code.jump(end);
            self.code.mark(nonnegative);
        }
        self.code.emit(&[
            0x48,
            0x39,
            0xc8,
            0x0f,
            0x90 + condition,
            0xc0,
            0x0f,
            0xb6,
            0xc0,
        ]);
        self.code.mark(end);
    }

    fn check_range(&mut self, signed: bool, ty: Type) {
        if signed && ty != Type::I64 {
            self.code.compare(minimum(ty) as u64);
            self.code.branch(LESS, TRAP);
        }
        if ty != Type::U64 && !(signed && ty == Type::I64) {
            self.code.compare(maximum(ty));
            self.code.branch(if signed { GREATER } else { ABOVE }, TRAP);
        }
    }
}
