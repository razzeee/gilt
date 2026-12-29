use super::{JsonFields, Program, ViewModule};
use serde::Deserialize;
use std::fmt::Write;

fn emit_fields(
    fields: JsonFields,
    name: &str,
    root: bool,
    declarations: &mut String,
    tables: &mut String,
    names: &mut std::collections::BTreeSet<String>,
) -> Result<(), String> {
    let prefix = if root { "record" } else { "item" };
    let record = format!("gilt_json_{prefix}_{name}");
    if !names.insert(record.clone()) {
        return Err(format!("ambiguous native JSON item name: {record}"));
    }
    let mut declaration = String::from("typedef struct {\n");
    if root {
        declaration.push_str("    gilt_utf8 storage;\n    void *allocations;\n");
    }
    let mut table = format!("static const JsonField fields_{record}[] = {{\n");
    for (key, field) in fields.0 {
        if key.len() > 253 || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(format!(
                "{name}.{key}: expected a native JSON identifier of at most 253 bytes"
            ));
        }
        let kind = match field.kind.as_str() {
            "string" => "JSON_STRING",
            "bool" => "JSON_BOOL",
            "u8" => "JSON_U8",
            "u64" => "JSON_U64",
            "list" => "JSON_LIST",
            _ => return Err(format!("{name}.{key}: unsupported JSON field")),
        };
        let item = if let Some(children) = field.fields {
            let child = format!("{name}_{key}");
            emit_fields(children, &child, false, declarations, tables, names)?;
            format!("fields_gilt_json_item_{child}, sizeof(gilt_json_item_{child})")
        } else {
            "NULL, 0".into()
        };
        writeln!(declaration, "    gilt_json_field field_{key};").unwrap();
        writeln!(
            table,
            "    {{\"{key}\", offsetof({record}, field_{key}), {kind}, {}, {}, {}, {item}}},",
            field.optional as u8,
            field.nullable as u8,
            field.limit.unwrap_or(1_048_576)
        )
        .unwrap();
    }
    writeln!(declarations, "{declaration}}} {record};").unwrap();
    writeln!(tables, "{table}    {{0}}\n}};").unwrap();
    Ok(())
}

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
        let mut names = std::collections::BTreeSet::new();
        for (name, schema) in &self.json_schemas {
            let fields = JsonFields::deserialize(schema).map_err(|e| e.to_string())?;
            if !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                return Err(format!("unsupported native JSON decoder `{name}`"));
            }
            let record = format!("gilt_json_record_{name}");
            let decode =
                format!("gilt_json_error gilt_json_decode_{name}(gilt_utf8 input, {record} *out)");
            let encode = format!(
                "gilt_json_error gilt_json_encode_{name}(const {record} *record, gilt_utf8 *out)"
            );
            let release = format!("void gilt_json_release_{name}({record} *record)");
            let (mut declaration, mut table) = (String::new(), String::new());
            emit_fields(fields, name, true, &mut declaration, &mut table, &mut names)?;
            header.push_str(&declaration);
            writeln!(header, "{decode};\n{encode};\n{release};").unwrap();
            c.push_str(&declaration);
            c.push_str(&table);
            writeln!(
                c,
                r#"{decode} {{
    if (!out) return json_error("$", "missing output");
    {record} *next = calloc(1, sizeof *next);
    if (!next) return json_error("$", "allocation failed");
    gilt_json_error error = json_read(fields_{record}, input, next, &next->storage, &next->allocations);
    if (!error.reason) *out = *next;
    free(next);
    return error;
}}
{encode} {{
    if (!record || !out) return json_error("$", "missing argument");
    return json_write(fields_{record}, record, out);
}}
{release} {{
    if (!record) return;
    json_free(record->allocations);
    gilt_utf8_release(&record->storage);
    *record = ({record}){{0}};
}}"#
            )
            .unwrap();
        }
        Ok((c, header))
    }
}
