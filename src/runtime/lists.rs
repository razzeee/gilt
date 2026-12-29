use super::{Access, BTreeMap, Binding, Parsed, Parser, Step};

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Collection {
    pub element: String,
    key: Option<(usize, usize)>,
}

#[derive(Default)]
pub(super) struct Record {
    pub fields: BTreeMap<String, (usize, usize)>,
    pub size: usize,
}

impl Parser<'_> {
    pub(super) fn exchange_lists(&mut self, op: &str, at: usize) -> Parsed<(String, Step)> {
        if self.captured.is_some() || self.in_scope() {
            return Err(self.error("list exchange requires serial execution outside task scopes"));
        }
        let read = op == "read_lists";
        self.i += 2;
        let mut rows = super::BTreeSet::new();
        let mut owners = Vec::new();
        let mut element = String::new();
        loop {
            let name = self.peek().to_owned();
            self.check_buffer(&name)?;
            let Some(list) = self.lists.get(&name).filter(|list| list.key.is_none()) else {
                return Err(self.error("expected a typed list owner"));
            };
            if !element.is_empty() && element != list.element {
                return Err(self.error("nested lists require the same record type"));
            }
            element.clone_from(&list.element);
            if !rows.insert(name.clone()) {
                return Err(self.error("expected distinct list owners"));
            }
            self.access(
                &name,
                self.tokens[self.i].start,
                if read { Access::Resize } else { Access::Read },
            )?;
            owners.push(format!(
                "{{&v_{name},&len_{name},&cap_{name},limit_{name}}}"
            ));
            self.i += 1;
            if !self.eat(",") {
                break;
            }
        }
        self.expect(")")?;
        let record = &self.records[&element];
        let mut fields: Vec<_> = record.fields.iter().collect();
        fields.sort_by_key(|(_, (offset, _))| *offset);
        let schema = fields
            .iter()
            .map(|(name, (_, width))| format!("{name}:{width}"))
            .collect::<Vec<_>>()
            .join(",");
        let header = super::c_string(&format!("GL1:{element}{{{schema}}}\n"));
        let widths = fields
            .iter()
            .map(|(_, (_, width))| width.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let args = format!(
            "{header},(const uint8_t[]){{{widths}}},{},(ListRow[]){{{}}},{}",
            record.size,
            owners.join(","),
            owners.len()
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
            let width = match self.peek() {
                "u64" => 8,
                "u8" => 1,
                ty if self.task_type(ty) => 0,
                _ => return Err(self.error("unknown record field type")),
            };
            fields.insert(field.clone(), self.peek().to_owned());
            self.i += 1;
            if width != 0 {
                record.fields.insert(field, (record.size, width));
                record.size += width;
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
        element: String,
        map: bool,
    ) -> Parsed<(String, Step)> {
        if !self.budget || self.captured.is_some() {
            return Err(self.error("list creation requires a program budget and serial execution"));
        }
        self.expect("[")?;
        let limit = self.expr(1)?;
        self.expect("]")?;
        let key = if map {
            self.expect("by")?;
            let field = self.records[&element]
                .fields
                .get(self.peek())
                .copied()
                .ok_or_else(|| self.error("expected a declared integer key field"))?;
            self.i += 1;
            Some(field)
        } else {
            None
        };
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
        op: &str,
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
            "append" => {
                let (prepare, validate, store) = self.item(&element)?;
                (
                    prepare,
                    format!(
                        "{validate}len_{name}<limit_{name} &&
                    reserve_bytes(&v_{name},len_{name}*{size},&cap_{name},{size},&remaining)"
                    ),
                    format!("uint8_t *dest=v_{name}+len_{name}*{size}; {store} len_{name}++;"),
                )
            }
            "replace" => {
                let index = self.expr(1)?;
                self.expect(",")?;
                let (prepare, validate, store) = self.item(&element)?;
                (
                    format!("U index={index}; {prepare}"),
                    format!("{validate}index<len_{name}"),
                    format!("uint8_t *dest=v_{name}+index*{size}; {store}"),
                )
            }
            "remove" => {
                let index = self.expr(1)?;
                (
                    format!("U index={index};"),
                    format!("index<len_{name}"),
                    format!("remove_item(v_{name},index,--len_{name},{size});"),
                )
            }
            _ => return Err(self.error("expected append, replace or remove for a typed list")),
        };
        self.expect(")")?;
        self.access(
            &name,
            site,
            if op == "replace" {
                Access::Write
            } else {
                Access::Resize
            },
        )?;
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
        op: &str,
        at: usize,
        name: &str,
        site: usize,
        element: &str,
        (offset, width): (usize, usize),
    ) -> Parsed<(String, Step)> {
        let size = self.records[element].size;
        let (prepare, validate, store) = match op {
            "insert" | "replace" => self.item(element)?,
            "lookup" | "remove" => (
                format!("U field_{offset}={};", self.expr(1)?),
                String::new(),
                String::new(),
            ),
            _ => return Err(self.error("expected insert, lookup, replace or remove for a map")),
        };
        self.expect(")")?;
        let action = match op {
            "lookup" => Access::Read,
            "replace" => Access::Write,
            _ => Access::Resize,
        };
        self.access(name, site, action)?;
        let (condition, edit, previous) = if op == "insert" {
            (
                format!(
                    "!found && len_{name}<limit_{name} &&
                    reserve_bytes(&v_{name},len_{name}*{size},&cap_{name},{size},&remaining)"
                ),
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
            if op == "replace" {
                edit += &format!("uint8_t *dest=v_{name}+index*{size}; {store}");
            } else if op == "remove" {
                edit += &format!("remove_item(v_{name},index,--len_{name},{size});");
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

    fn item(&mut self, element: &str) -> Parsed<(String, String, String)> {
        let mut fields = self.records[element].fields.clone();
        self.expect(element)?;
        self.expect("{")?;
        let mut prepare = String::new();
        let mut validate = String::new();
        let mut store = String::new();
        loop {
            let (offset, width) = fields
                .remove(self.peek())
                .ok_or_else(|| self.error(&format!("unknown or duplicate field of `{element}`")))?;
            self.i += 1;
            self.expect(":")?;
            let value = self.expr(1)?;
            prepare += &format!("U field_{offset}={value};\n");
            if width == 1 {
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
        Ok((prepare, validate, store))
    }
}
