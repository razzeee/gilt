use super::{Access, Parsed, Parser, Step};

impl Parser<'_> {
    pub(super) fn is_store(&self) -> bool {
        self.vars.contains_key(self.peek())
            && self.transfers.get(self.peek()) == Some(&"store owner")
    }

    pub(super) fn store_owner(&mut self) -> Parsed<String> {
        if !self.is_store() {
            return Err(self.error("expected a store.create or store.memfd owner"));
        }
        let name = self.peek().to_owned();
        self.i += 1;
        Ok(name)
    }

    pub(super) fn store_binding(&mut self, name: String, at: usize) -> Parsed<(String, Step)> {
        if !cfg!(target_os = "linux") {
            return Err(self.error("std.v1.store requires the Linux native C runtime"));
        }
        self.services
            .transfers
            .entry("store")
            .or_insert((at, "store"));
        let op = self.peek().to_owned();
        if !matches!(
            op.as_str(),
            "create" | "memfd" | "append" | "decimal" | "hex" | "seal" | "release"
        ) {
            return Err(
                self.error("expected store.create, memfd, append, decimal, hex, seal or release")
            );
        }
        self.i += 1;
        self.expect("(")?;
        let (ty, kind, args) = if matches!(op.as_str(), "create" | "memfd") {
            if op == "memfd" {
                self.services
                    .transfers
                    .entry("memfd")
                    .or_insert((at, "store"));
            }
            (
                "Store __attribute__((cleanup(store_cleanup)))",
                "store owner",
                self.expr(1)?.to_string(),
            )
        } else {
            let owner = self.store_owner()?;
            let mut args = format!("&v_{owner}");
            match op.as_str() {
                "append" => {
                    self.expect(",")?;
                    let data = self.peek().to_owned();
                    if !self.bytes.contains(&data) {
                        return Err(self.error("expected a fixed bytes array"));
                    }
                    self.access(&data, self.tokens[self.i].start, Access::Read)?;
                    self.i += 1;
                    self.expect(",")?;
                    let start = self.expr(1)?;
                    self.expect(",")?;
                    let size = self.expr(1)?;
                    args += &format!(",v_{data},sizeof v_{data},{start},{size}");
                }
                "decimal" | "hex" => {
                    self.expect(",")?;
                    args += &format!(",{}", self.expr(1)?);
                }
                "seal" | "release" => {}
                _ => unreachable!(),
            }
            ("StoreResult", "store", args)
        };
        self.expect(")")?;
        self.expect(";")?;
        self.vars.insert(name.clone(), 0);
        self.transfers.insert(name.clone(), kind);
        Ok((
            format!("{ty} v_{name}=store_{op}({args});"),
            Step::Service(
                "store operations are",
                at..self.tokens[self.i - 2].start + 1,
            ),
        ))
    }
}
