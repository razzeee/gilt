use super::{Access, Parsed, Parser, Step};

pub(super) fn field(name: &str) -> bool {
    matches!(
        name,
        "ok" | "count"
            | "sendfile_count"
            | "invalid_data"
            | "closed"
            | "refused"
            | "reset"
            | "timeout"
            | "zero_progress"
            | "host_error"
            | "size_limit"
    )
}

impl Parser<'_> {
    fn tcp_owner(&mut self) -> Parsed<String> {
        let name = self.peek().to_owned();
        if self.transfers.get(&name) != Some(&"tcp connection") {
            return Err(self.error("expected a connection owned by a tcp.connect binding"));
        }
        self.i += 1;
        Ok(name)
    }

    pub(super) fn tcp_binding(
        &mut self,
        name: String,
        at: usize,
        op: &str,
    ) -> Parsed<(String, Step)> {
        if !cfg!(target_os = "linux") {
            return Err(self.error("std.v1.tcp requires the Linux native C runtime"));
        }
        if !matches!(op, "connect" | "write" | "close") {
            return Err(self.error("expected `tcp.connect`, `tcp.write` or `tcp.close`"));
        }
        self.services.transfers.entry("tcp").or_insert((at, "tcp"));
        self.i += 1;
        self.expect("(")?;
        let call = match op {
            "connect" => {
                let index = self.number()?;
                if index == 0 {
                    return Err(self.error("expected tcp argument index starting at 1"));
                }
                self.expect(",")?;
                let port = self.expr(1)?;
                self.expect(",")?;
                let end = self.deadline_name()?;
                format!("tcp_connect({index}ULL,{port},v_{end})")
            }
            "write" => {
                let owner = self.tcp_owner()?;
                self.expect(",")?;
                let (write, source) = if self.is_store() {
                    ("tcp_write_store", format!("&v_{}", self.store_owner()?))
                } else {
                    let data = self.peek().to_owned();
                    if !self.bytes.contains(&data) {
                        return Err(self.error("expected a fixed bytes array or store owner"));
                    }
                    self.access(&data, self.tokens[self.i].start, Access::Read)?;
                    self.i += 1;
                    ("tcp_write_array", format!("v_{data},sizeof v_{data}"))
                };
                self.expect(",")?;
                let start = self.expr(1)?;
                self.expect(",")?;
                let count = self.expr(1)?;
                self.expect(",")?;
                let end = self.deadline_name()?;
                format!("{write}(&v_{owner},{source},{start},{count},v_{end})")
            }
            _ => format!("tcp_close(&v_{})", self.tcp_owner()?),
        };
        self.expect(")")?;
        self.expect(";")?;
        let (kind, cleanup) = if op == "connect" {
            ("tcp connection", " __attribute__((cleanup(tcp_release)))")
        } else {
            ("tcp", "")
        };
        self.vars.insert(name.clone(), 0);
        self.transfers.insert(name.clone(), kind);
        let mut code = format!("TcpResult v_{name}{cleanup}={call};");
        if op == "connect" {
            code += &format!("tcp_track(&v_{name});");
        }
        Ok((
            code,
            Step::Service("TCP calls are", at..self.tokens[self.i - 2].start + 1),
        ))
    }
}
