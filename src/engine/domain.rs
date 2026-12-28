use super::{BigInt, Program, Type, Value, Zero};

pub(crate) fn size(program: &Program, ty: Type) -> Option<BigInt> {
    fn count(program: &Program, ty: Type, budget: &mut usize) -> Option<BigInt> {
        *budget = budget.checked_sub(1)?;
        match ty {
            Type::Bool => Some(2.into()),
            Type::Record(id) => program.records[id]
                .fields
                .iter()
                .try_fold(BigInt::from(1), |n, f| {
                    Some(n * count(program, f.value, budget)?)
                }),
            _ if ty.tagged() => ty
                .variants(&program.enums)
                .try_fold(BigInt::zero(), |n, case| {
                    Some(
                        n + match case.payload(ty) {
                            Some(t) => count(program, t, budget)?,
                            None => 1.into(),
                        },
                    )
                }),
            _ => Some(ty.maximum()? - ty.minimum() + 1),
        }
    }
    count(program, ty, &mut 50_000)
}

pub(crate) fn value(program: &Program, ty: Type, mut index: BigInt) -> Value {
    if let Type::Record(id) = ty {
        let record = &program.records[id];
        let fields = record
            .fields
            .iter()
            .map(|f| {
                let radix = size(program, f.value).unwrap();
                let field = value(program, f.value, &index % &radix);
                index /= radix;
                (f.name.clone(), field)
            })
            .collect();
        return Value::Record(record.name.clone(), fields);
    }
    if ty.tagged() {
        for case in ty.variants(&program.enums) {
            let payload = case.payload(ty);
            let count = payload.map_or_else(|| 1.into(), |t| size(program, t).unwrap());
            if index < count {
                return Value::Tagged(case, payload.map(|t| Box::new(value(program, t, index))));
            }
            index -= count;
        }
        unreachable!()
    }
    if ty == Type::Bool {
        Value::Bool(!index.is_zero())
    } else {
        if !ty.is_unsigned() {
            index += ty.minimum();
        }
        Value::Number(index)
    }
}
