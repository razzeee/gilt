use super::{Access, BTreeMap, Binding, Parsed, Parser, Step};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Operation {
    Append,
    Reserve,
    Truncate,
    Replace,
    Remove,
    Insert,
    Lookup,
}

impl Operation {
    pub(super) fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "append" => Self::Append,
            "reserve" => Self::Reserve,
            "truncate" => Self::Truncate,
            "replace" => Self::Replace,
            "remove" => Self::Remove,
            "insert" => Self::Insert,
            "lookup" => Self::Lookup,
            _ => return None,
        })
    }

    pub(super) fn check_owner(self, owner: Option<&Collection>) -> Result<(), &'static str> {
        use Operation::*;
        match (owner.map(|c| c.key.is_some()), self) {
            (None, Append | Reserve | Truncate)
            | (Some(false), Append | Replace | Remove)
            | (Some(true), Insert | Lookup | Replace | Remove) => Ok(()),
            (None, _) => Err("expected a typed list or map"),
            (Some(false), _) => Err("expected append, replace or remove for a typed list"),
            (Some(true), _) => Err("expected insert, lookup, replace or remove for a map"),
        }
    }

    fn access(self) -> Access {
        match self {
            Self::Lookup => Access::Read,
            Self::Replace => Access::Write,
            Self::Append | Self::Reserve | Self::Truncate | Self::Remove | Self::Insert => {
                Access::Resize
            }
        }
    }
}

#[derive(Default)]
struct Item {
    prepare: String,
    validate: String,
    store: String,
}

fn grow(name: &str, size: usize) -> String {
    format!(
        "len_{name}<limit_{name} && reserve_bytes(&v_{name},len_{name}*{size},&cap_{name},{size},&remaining)==STORAGE_OK"
    )
}

fn replace(name: &str, size: usize, store: &str) -> String {
    format!("uint8_t *dest=v_{name}+index*{size}; {store}")
}

fn remove(name: &str, size: usize) -> String {
    format!("remove_item(v_{name},index,--len_{name},{size});")
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Collection {
    pub element: String,
    key: Option<(usize, Field)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    Byte,
    Integer,
    String,
}

impl Field {
    pub(super) fn width(self) -> usize {
        match self {
            Self::Byte => 1,
            Self::Integer | Self::String => 8,
        }
    }
}

#[derive(Default)]
pub(super) struct Record {
    pub fields: BTreeMap<String, (usize, Field)>,
    pub size: usize,
}

pub(super) fn string_key_table(keys: &BTreeMap<String, usize>) -> String {
    let mut ranks = String::new();
    let mut values = String::new();
    for (rank, (text, id)) in keys.iter().enumerate() {
        ranks += &format!("static const U key_{id}={rank};\n");
        values += &format!("{{{}, {}}},\n", super::c_string(text), text.len());
    }
    format!(
        "{ranks}static void output_key(FILE *sink,U key) {{
            static const struct {{const char *bytes; size_t len;}} keys[]={{
                {values}
            }};
            size_t n=keys[key].len;
            if(host_failed(\"text\",fwrite(keys[key].bytes,1,n,sink)!=n)) fail(\"write failed\");
        }}\n"
    )
}

impl Parser<'_> {
    pub(super) fn exchange_lists(&mut self, op: &str, at: usize) -> Parsed<(String, Step)> {
        if self.captured.is_some() || self.in_scope() {
            return Err(self.error("list exchange requires serial execution outside task scopes"));
        }
        let read = op == "read_lists";
        self.i += 2;
        let mut seen_owners = super::BTreeSet::new();
        let mut row_initializers = Vec::new();
        let mut element = None;
        loop {
            let name = self.peek().to_owned();
            self.check_buffer(&name)?;
            let Some(list) = self.lists.get(&name).filter(|list| list.key.is_none()) else {
                return Err(self.error("expected a typed list owner"));
            };
            if element.get_or_insert_with(|| list.element.clone()) != &list.element {
                return Err(self.error("nested lists require the same record type"));
            }
            if !seen_owners.insert(name.clone()) {
                return Err(self.error("expected distinct list owners"));
            }
            self.access(
                &name,
                self.tokens[self.i].start,
                if read { Access::Resize } else { Access::Read },
            )?;
            row_initializers.push(format!(
                "{{&v_{name},&len_{name},&cap_{name},limit_{name}}}"
            ));
            self.i += 1;
            if !self.eat(",") {
                break;
            }
        }
        self.expect(")")?;
        let element = element.unwrap();
        let record = &self.records[&element];
        let mut fields: Vec<_> = record.fields.iter().collect();
        fields.sort_by_key(|(_, (offset, _))| *offset);
        let schema = fields
            .iter()
            .map(|(name, (_, field))| format!("{name}:{}", field.width()))
            .collect::<Vec<_>>()
            .join(",");
        let header = super::c_string(&format!("GL1:{element}{{{schema}}}\n"));
        let widths = fields
            .iter()
            .map(|(_, (_, field))| field.width().to_string())
            .collect::<Vec<_>>()
            .join(",");
        let args = format!(
            "{header},(const uint8_t[]){{{widths}}},{},(ListRow[]){{{}}},{}",
            record.size,
            row_initializers.join(","),
            row_initializers.len()
        );
        if read {
            let (yes, no) = self.branches(at, None)?;
            let no = no.ok_or_else(|| self.error("expected `else` for list input failure"))?;
            Ok((
                format!(
                    "if(read_lists({args},&remaining)) {} else {}",
                    yes.code, no.code
                ),
                Step::Buffer,
            ))
        } else {
            self.expect(";")?;
            Ok((format!("write_lists({args},sink);"), Step::Buffer))
        }
    }

    pub(super) fn record(&mut self) -> Parsed<(String, Step)> {
        if self.depth != 1 {
            return Err(self.error("declare list records at program scope"));
        }
        self.i += 1;
        let name = self.peek().to_owned();
        if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') || self.task_type(&name)
        {
            return Err(self.error("expected a fresh record name"));
        }
        self.i += 1;
        self.expect("{")?;
        let mut record = Record::default();
        let mut fields = BTreeMap::new();
        loop {
            let field = self.peek().to_owned();
            if !field.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                || fields.contains_key(&field)
            {
                return Err(self.error("expected a fresh field name"));
            }
            self.i += 1;
            self.expect(":")?;
            let kind = match self.peek() {
                "u64" => Some(Field::Integer),
                "u8" => Some(Field::Byte),
                ty if self.task_type(ty) => None,
                "string" => {
                    self.string_keys.entry(String::new()).or_insert(0);
                    Some(Field::String)
                }
                _ => {
                    return Err(
                        self.error("unknown record field type; map keys require u8, u64 or string")
                    );
                }
            };
            fields.insert(field.clone(), self.peek().to_owned());
            self.i += 1;
            if let Some(kind) = kind {
                record.fields.insert(field, (record.size, kind));
                record.size += kind.width();
            }
            if !self.eat(",") || self.peek() == "}" {
                break;
            }
        }
        self.expect("}")?;
        if record.fields.len() == fields.len() {
            self.records.insert(name.clone(), record);
        }
        self.tasks.records.insert(name, fields);
        Ok((String::new(), Step::Buffer))
    }

    pub(super) fn list(
        &mut self,
        name: String,
        token: super::Token<'_>,
        map: bool,
    ) -> Parsed<(String, Step)> {
        let element = token.text.to_owned();
        self.expect("[")?;
        let limit = self.expr(1)?;
        self.expect("]")?;
        let key = if map {
            self.expect("by")?;
            let field = self.records[&element]
                .fields
                .get(self.peek())
                .copied()
                .ok_or_else(|| self.error("expected a declared map key field"))?;
            Some(field)
        } else {
            None
        };
        for (field, &(offset, kind)) in &self.records[&element].fields {
            if kind == Field::String && key != Some((offset, kind)) {
                let at = if map { self.tokens[self.i] } else { token };
                return Err(super::Diagnostic::new(
                    "runtime",
                    format!("string field `{field}` must be the map key"),
                    at.start,
                    at.start + at.text.len(),
                ));
            }
        }
        if map {
            self.i += 1;
        }
        self.lists.insert(name.clone(), Collection { element, key });
        self.vars.insert(name.clone(), 0);
        self.buffers.push(name.clone());
        let body = self.block()?;
        self.buffers.pop();
        self.moved.remove(&name);
        self.vars.remove(&name);
        self.lists.remove(&name);
        Ok((
            format!(
                "{{U limit_{name}={limit}, len_{name}=0, cap_{name}=0;
uint8_t *v_{name}=NULL;
{}
free(v_{name}); remaining+=cap_{name};}}",
                body.code
            ),
            Step::Buffer,
        ))
    }

    pub(super) fn edit_list(
        &mut self,
        op: Operation,
        at: usize,
        name: String,
        site: usize,
    ) -> Parsed<(String, Step)> {
        let Collection { element, key } = self.lists[&name].clone();
        let size = self.records[&element].size;
        if let Some(key) = key {
            return self.map_operation(op, at, &name, site, &element, key);
        }
        let (prepare, condition, edit) = match op {
            Operation::Append => {
                let Item {
                    prepare,
                    validate,
                    store,
                } = self.item(&element)?;
                (
                    prepare,
                    format!("{validate}{}", grow(&name, size)),
                    format!("uint8_t *dest=v_{name}+len_{name}*{size}; {store} len_{name}++;"),
                )
            }
            Operation::Replace => {
                let index = self.expr(1)?;
                self.expect(",")?;
                let Item {
                    prepare,
                    validate,
                    store,
                } = self.item(&element)?;
                (
                    format!("U index={index}; {prepare}"),
                    format!("{validate}index<len_{name}"),
                    replace(&name, size, &store),
                )
            }
            Operation::Remove => {
                let index = self.expr(1)?;
                (
                    format!("U index={index};"),
                    format!("index<len_{name}"),
                    remove(&name, size),
                )
            }
            _ => unreachable!(),
        };
        self.expect(")")?;
        self.access(&name, site, op.access())?;
        let (yes, no) = self.branches(at, None)?;
        let no = no.ok_or_else(|| self.error("expected `else` for list edit failure"))?;
        Ok((
            format!(
                "{{{prepare} if({condition}) {{ {edit} {} }} else {} }}",
                yes.code, no.code
            ),
            Step::Buffer,
        ))
    }

    fn map_operation(
        &mut self,
        op: Operation,
        at: usize,
        name: &str,
        site: usize,
        element: &str,
        (offset, kind): (usize, Field),
    ) -> Parsed<(String, Step)> {
        let width = kind.width();
        let size = self.records[element].size;
        let Item {
            prepare,
            validate,
            store,
        } = match op {
            Operation::Insert | Operation::Replace => self.item(element)?,
            Operation::Lookup | Operation::Remove => Item {
                prepare: format!("U field_{offset}={};", self.field_value(kind)?),
                ..Item::default()
            },
            _ => unreachable!(),
        };
        self.expect(")")?;
        self.access(name, site, op.access())?;
        let (condition, edit, previous) = if op == Operation::Insert {
            (
                format!("!found && {}", grow(name, size)),
                format!(
                    "uint8_t *dest=v_{name}+index*{size};
                    memmove(dest+{size},dest,(len_{name}-index)*{size});
                    {store} len_{name}++;"
                ),
                None,
            )
        } else {
            self.expect("as")?;
            let old = self.fresh_name()?;
            let mut edit = format!(
                "uint8_t v_{old}[{size}]; U len_{old}=1;
                memcpy(v_{old},v_{name}+index*{size},{size});"
            );
            if op == Operation::Replace {
                edit += &replace(name, size, &store);
            } else if op == Operation::Remove {
                edit += &remove(name, size);
            }
            ("found".to_owned(), edit, Some(old))
        };
        let binding = previous
            .as_deref()
            .map(|old| Binding::Snapshot(old, element));
        let (yes, no) = self.branches(at, binding)?;
        let no = no.ok_or_else(|| self.error("expected `else` for map operation"))?;
        Ok((format!(
            "{{{prepare}
            U index=map_position(v_{name},len_{name},{size},{offset},{width},field_{offset});
            int found=index<len_{name} && list_field(v_{name},index*{size}+{offset},{width})==field_{offset};
            if({validate}{condition}) {{ {edit} {} }} else {} }}",
            yes.code, no.code), Step::Buffer))
    }

    fn field_value(&mut self, kind: Field) -> Parsed<String> {
        if kind != Field::String {
            if self.peek().starts_with('"') {
                return Err(self.error("expected an integer field value"));
            }
            return Ok(self.expr(1)?.to_string());
        }
        if self.peek().starts_with('"') {
            let text = crate::syntax::decode_string(self.tokens[self.i])?;
            self.i += 1;
            let next = self.string_keys.len();
            let id = self.string_keys.entry(text).or_insert(next);
            return Ok(format!("key_{id}"));
        }
        let error = self.error("expected a string key");
        let name = self.peek().to_owned();
        if !self.snapshots.contains_key(&name) && self.list_element(&name).is_none() {
            return Err(error);
        }
        let at = self.tokens[self.i].start;
        let value = self.variable()?;
        if !value.is_string_key() {
            return Err(error);
        }
        self.access(&name, at, Access::Read)?;
        Ok(value.to_string())
    }

    fn item(&mut self, element: &str) -> Parsed<Item> {
        let mut fields = self.records[element].fields.clone();
        self.expect(element)?;
        self.expect("{")?;
        let mut prepare = String::new();
        let mut validate = String::new();
        let mut store = String::new();
        loop {
            let (offset, kind) = fields
                .remove(self.peek())
                .ok_or_else(|| self.error(&format!("unknown or duplicate field of `{element}`")))?;
            self.i += 1;
            self.expect(":")?;
            let value = self.field_value(kind)?;
            prepare += &format!("U field_{offset}={value};\n");
            if kind == Field::Byte {
                validate += &format!("field_{offset}<=255 && ");
                store += &format!("dest[{offset}]=field_{offset};\n");
            } else {
                store += &format!("memcpy(dest+{offset},&field_{offset},8);\n");
            }
            if !self.eat(",") || self.peek() == "}" {
                break;
            }
        }
        if let Some(field) = fields.keys().next() {
            return Err(self.error(&format!("missing field `{field}` of `{element}`")));
        }
        self.expect("}")?;
        Ok(Item {
            prepare,
            validate,
            store,
        })
    }
}
