use super::{Program, Type, domain};

pub(super) fn copy(value: &str, ty: Type) -> String {
    match ty {
        Type::Record(id) => format!("record{id}({value})"),
        Type::Enum(id) => format!("enum{id}({value})"),
        Type::Option(_) | Type::Result(..) => format!(
            "((pair) => {{ const x = pairValue(pair); if (!({})) throw new TypeError('invalid payload'); return x; }})({value})",
            domain("x", ty)
        ),
        _ => format!(
            "((x) => {{ if (!({})) throw new TypeError('invalid field'); return x; }})({value})",
            domain("x", ty)
        ),
    }
}

pub(super) fn helpers(program: &Program, out: &mut String) {
    if program.records.is_empty() && program.enums.is_empty() {
        return;
    }
    out.push_str(r#"function equal(a,b) {
  return a === b || (typeof a === 'object' && typeof b === 'object' && Object.keys(a).every(k => equal(a[k],b[k])));
}
function pairValue(x) {
  if (!Array.isArray(x) || x.length !== 2) throw new TypeError('expected pair');
  return Object.freeze([x[0],x[1]]);
}
"#);
    for (id, decl) in program.enums.iter().enumerate() {
        out.push_str(&format!(
            "function enum{id}(x) {{\n  const [tag,value] = pairValue(x);\n  switch(tag) {{\n"
        ));
        for variant in &decl.variants {
            let payload = variant
                .payload
                .map_or_else(|| "value".into(), |t| copy("value", t));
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
        out.push_str(&format!("function record{id}(x) {{\n  if (!x || typeof x !== 'object' || Array.isArray(x) || Reflect.ownKeys(x).length !== {}) throw new TypeError('expected {}');\n", record.fields.len(), record.name));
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
                copy(&format!("x.{}", field.name), field.value)
            ));
        }
        out.push_str("  });\n}\n");
    }
}
