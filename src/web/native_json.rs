use super::{JsonFields, Program, ViewModule};
use serde::Deserialize;
use std::fmt::Write;

impl ViewModule<'_> {
    pub fn emit_json_library(&self, program: &Program) -> Result<(String, String), String> {
        let (mut c, mut header) = crate::native::emit_library(program)?;
        if program.first_string.is_none() {
            header.push_str(include_str!("../native_strings.h"));
            c.push_str(include_str!("../native_strings.h"));
            c.push_str(include_str!("../native_strings.c"));
        }
        header.push_str(include_str!("../native_json.h"));
        c.push_str(include_str!("../native_json.h"));
        c.push_str(include_str!("../native_json.c"));
        for (name, schema) in &self.json_schemas {
            let fields = JsonFields::deserialize(schema).map_err(|e| e.to_string())?;
            let identifier = |s: &str| s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
            if !identifier(name)
                || fields
                    .0
                    .iter()
                    .any(|(key, _)| !identifier(key) || key.len() > 253)
            {
                return Err("unsupported native JSON identifier".into());
            }
            let record = format!("gilt_json_record_{name}");
            let decode =
                format!("gilt_json_error gilt_json_decode_{name}(gilt_utf8 input, {record} *out)");
            let encode = format!(
                "gilt_json_error gilt_json_encode_{name}(const {record} *record, gilt_utf8 *out)"
            );
            let mut declaration = String::from("typedef struct {\n    gilt_utf8 storage;\n");
            let mut table = format!("static const JsonField fields_{name}[] = {{\n");
            for (key, field) in fields.0 {
                let kind = match field.kind.as_str() {
                    "string" => "JSON_STRING",
                    "bool" => "JSON_BOOL",
                    "u8" => "JSON_U8",
                    "u64" => "JSON_U64",
                    _ => return Err(format!("{name}.{key}: expected flat JSON field")),
                };
                writeln!(declaration, "    gilt_json_field field_{key};").unwrap();
                writeln!(
                    table,
                    "    {{\"$.{key}\", offsetof({record}, field_{key}), {kind}, {}, {}, {}}},",
                    field.optional as u8,
                    field.nullable as u8,
                    field.limit.unwrap_or(1_048_576)
                )
                .unwrap();
            }
            writeln!(declaration, "}} {record};").unwrap();
            header.push_str(&declaration);
            writeln!(header, "{decode};\n{encode};").unwrap();
            c.push_str(&declaration);
            c.push_str(&table);
            writeln!(
                c,
                r#"    {{0}}
}};
{decode} {{
    if (!out) return json_error("$", "missing output");
    {record} *next = calloc(1, sizeof *next);
    if (!next) return json_error("$", "allocation failed");
    gilt_json_error error = json_read(fields_{name}, input, next, &next->storage);
    if (!error.reason) *out = *next;
    free(next);
    return error;
}}
{encode} {{
    if (!record || !out) return json_error("$", "missing argument");
    return json_write(fields_{name}, record, out);
}}"#
            )
            .unwrap();
        }
        Ok((c, header))
    }
}
