use super::{Program, Type, domain};

pub(super) fn boundary(value: &str, ty: Type, convert: &str) -> String {
    match ty {
        Type::Record(id) => format!("record{id}({value}, {convert})"),
        Type::Enum(id) => format!("enum{id}({value}, {convert})"),
        Type::Option(_) | Type::Result(..) => {
            let [(_, a), (_, b)] = ty.cases().unwrap();
            let payload =
                |t: Option<Type>| t.map_or_else(|| "x".into(), |t| boundary("x", t, convert));
            format!(
                "(([tag,x]) => Object.freeze([tag,tag === 0 ? {} : {}]))(pairValue({value}))",
                payload(a),
                payload(b)
            )
        }
        Type::I8 | Type::I16 | Type::I32 | Type::U8 | Type::U16 | Type::U32 => {
            format!("{convert}({value})")
        }
        _ => value.into(),
    }
}

fn copy_field(value: &str, ty: Type) -> String {
    let converted = boundary(value, ty, "convert");
    if matches!(ty, Type::Record(_) | Type::Enum(_)) {
        return converted;
    }
    format!(
        "((x) => {{ if (convert !== Number && !({})) throw new TypeError('invalid field'); return x; }})({converted})",
        domain("x", ty)
    )
}

pub(super) fn helpers(program: &Program, out: &mut String) {
    out.push_str(r#"function readNumber(x) {
  if (!Number.isSafeInteger(x)) throw new TypeError('expected integer');
  return BigInt(x);
}
function identity(x) { return x; }
function equal(a,b) {
  return a === b || (typeof a === 'object' && typeof b === 'object' && Object.keys(a).every(k => equal(a[k],b[k])));
}
function pairValue(x) {
  if (!Array.isArray(x) || x.length !== 2) throw new TypeError('expected pair');
  return Object.freeze([x[0],x[1]]);
}
"#);
    for (id, decl) in program.enums.iter().enumerate() {
        out.push_str(&format!(
            "function enum{id}(x,convert) {{\n  const [tag,value] = pairValue(x);\n  switch(tag) {{\n"
        ));
        for variant in &decl.variants {
            let payload = variant
                .payload
                .map_or_else(|| "value".into(), |t| copy_field("value", t));
            let check = if variant.payload.is_none() {
                "if (value !== 0n) throw new TypeError('expected empty case'); "
            } else {
                ""
            };
            out.push_str(&format!(
                "    case {}: {check}return Object.freeze([tag,{payload}]);\n",
                variant.tag
            ));
        }
        out.push_str("    default: throw new TypeError('invalid tag');\n  }\n}\n");
    }
    for (id, record) in program.records.iter().enumerate() {
        out.push_str(&format!("function record{id}(x,convert) {{\n  if (!x || typeof x !== 'object' || Array.isArray(x) || Reflect.ownKeys(x).length !== {}) throw new TypeError('expected {}');\n", record.fields.len(), record.name));
        for field in &record.fields {
            out.push_str(&format!(
                "  if (!Object.hasOwn(x, '{}')) throw new TypeError('missing field {}');\n",
                field.name, field.name
            ));
        }
        out.push_str("  return Object.freeze({\n");
        for field in &record.fields {
            out.push_str(&format!(
                "    ['{}']: {},\n",
                field.name,
                copy_field(&format!("x.{}", field.name), field.value)
            ));
        }
        out.push_str("  });\n}\n");
    }
}
