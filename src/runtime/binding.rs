use super::{Access, Parsed, Parser, Step};
use crate::baseline::hash;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

const HEADER: &str = include_str!("binding.h");

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Declaration {
    target: String,
    services: Vec<String>,
    abi: String,
    max_bytes: u64,
    adapter: String,
    adapter_sha256: String,
    library: String,
    library_sha256: String,
}

pub struct NativeLibrary {
    limit: u64,
    name: String,
    library: Vec<u8>,
    adapter: String,
}

impl Declaration {
    pub(super) fn evidence(&self) -> Value {
        let mut info = json!(self);
        info["signatures"] = json!({
            "open":"u64 -> owned handle,status",
            "step":"handle,u32,input,output -> status,u64,u64",
            "close":"owned handle -> status"
        });
        info["effects"] = json!({
            "open":["allocate","acquire"],
            "step":["read_input","write_output","mutate_owner","close_on_failure"],
            "close":["release"]
        });
        info
    }

    pub(super) fn load(&self, root: &Path) -> Result<NativeLibrary, String> {
        if self.target != "linux-c"
            || self.services != ["native"]
            || self.abi != "bytes-v1"
            || self.max_bytes == 0
        {
            return Err(
                "native: expected linux-c, services [\"native\"], bytes-v1 and positive max_bytes"
                    .into(),
            );
        }
        let read = |name: &str, digest: &str| {
            if !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
            {
                return Err(format!("native: expected a file name, got `{name}`"));
            }
            let bytes = fs::read(root.join(name)).map_err(|e| format!("native {name}: {e}"))?;
            if hash(&bytes) != digest {
                return Err(format!("native {name}: SHA-256 mismatch"));
            }
            Ok(bytes)
        };
        if !self.adapter.ends_with(".c")
            || !self.library.starts_with("lib")
            || !self.library.contains(".so")
        {
            return Err("native: expected a C adapter and named shared library".into());
        }
        let adapter = String::from_utf8(read(&self.adapter, &self.adapter_sha256)?)
            .map_err(|e| e.to_string())?;
        let library = read(&self.library, &self.library_sha256)?;
        if !library.starts_with(b"\x7fELF") {
            return Err(format!(
                "native {}: expected an ELF shared library",
                self.library
            ));
        }
        Ok(NativeLibrary {
            limit: self.max_bytes,
            name: self.library.clone(),
            library,
            adapter,
        })
    }
}

impl NativeLibrary {
    fn headers(path: &Path) -> Result<String, String> {
        let output = Command::new("readelf")
            .env("LC_ALL", "C")
            .args(["-h", "-d", "-W"])
            .arg(path)
            .output()
            .map_err(|e| format!("readelf: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "readelf: {}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    pub(crate) fn check_dependency(&self, binary: &Path) -> Result<(), String> {
        let name = format!("[{}]", self.name);
        if !Self::headers(binary)?
            .lines()
            .any(|line| line.contains("(NEEDED)") && line.ends_with(&name))
        {
            return Err(format!("native {}: missing dynamic dependency", self.name));
        }
        Ok(())
    }

    pub(super) fn definitions(&self) -> String {
        format!(
            "#ifdef GILT_STREAM_NATIVE\n#define NATIVE_LIMIT {}ULL\n{HEADER}\n{}\n#endif\n",
            self.limit,
            include_str!("binding.c")
        )
    }

    pub(crate) fn link(&self, dir: &Path, command: &mut Command) -> Result<(), String> {
        let adapter = dir.join("adapter.c");
        fs::write(&adapter, format!("{HEADER}\n{}", self.adapter)).map_err(|e| e.to_string())?;
        let library = dir.join(&self.name);
        fs::write(&library, &self.library).map_err(|e| e.to_string())?;
        let headers = Self::headers(&library)?;
        if !headers
            .lines()
            .any(|line| line.split_whitespace().take(2).eq(["Type:", "DYN"]))
            || !headers
                .lines()
                .any(|line| line.starts_with("Dynamic section at offset"))
            || headers.lines().any(|line| {
                line.contains("(FLAGS_1)") && line.split_whitespace().any(|flag| flag == "PIE")
            })
        {
            return Err(format!(
                "native {}: expected an ELF shared library with a dynamic section",
                self.name
            ));
        }
        if headers
            .lines()
            .any(|line| line.contains("(SONAME)") && !line.ends_with(&format!("[{}]", self.name)))
        {
            return Err(format!("native {}: incompatible SONAME", self.name));
        }
        command
            .current_dir(dir)
            .arg(adapter)
            .arg("-Wl,-rpath,$ORIGIN")
            .arg("-Wl,--no-as-needed")
            .arg(&self.name);
        Ok(())
    }
}

impl Parser<'_> {
    fn borrowed_range(&mut self, access: Access) -> Parsed<(String, String)> {
        self.expect(",")?;
        let name = self.peek().to_owned();
        if !self.bytes.contains(&name) {
            return Err(self.error("expected a fixed bytes array"));
        }
        self.access(&name, self.tokens[self.i].start, access)?;
        self.i += 1;
        self.expect(",")?;
        let start = self.expr(1)?;
        self.expect(",")?;
        let len = self.expr(1)?;
        let args = format!("v_{name},sizeof v_{name},{start},{len}");
        Ok((name, args))
    }

    pub(super) fn native_binding(&mut self, name: String) -> Parsed<(String, Step)> {
        if self.in_scope()
            || self.in_helper
            || self.walking
            || self.lines
            || self.document
            || self.json
        {
            return Err(self.error("native calls require serial execution outside helpers, input readers and task scopes"));
        }
        let at = self.tokens[self.i].start;
        self.i += 1;
        self.expect(".")?;
        let op = self.peek().to_owned();
        self.i += 1;
        self.expect("(")?;
        let (ty, kind, args) = match op.as_str() {
            "open" => (
                "NativeOwner __attribute__((cleanup(native_cleanup)))",
                "native owner",
                self.expr(1)?.to_string(),
            ),
            "step" | "close" => {
                let owner = self.peek().to_owned();
                if self.transfers.get(&owner) != Some(&"native owner") {
                    return Err(self.error("expected a native.open owner"));
                }
                self.i += 1;
                let mut args = format!("&v_{owner}");
                if op == "step" {
                    self.expect(",")?;
                    let code = self.expr(1)?;
                    let (input, src) = self.borrowed_range(Access::Read)?;
                    let (output, dst) = self.borrowed_range(Access::Write)?;
                    if input == output {
                        return Err(self.error("native input and output must be distinct arrays"));
                    }
                    args += &format!(",{code},{src},{dst}");
                }
                ("NativeResult", "native", args)
            }
            _ => return Err(self.error("expected native.open, step or close")),
        };
        self.expect(")")?;
        self.expect(";")?;
        self.services
            .transfers
            .entry("native")
            .or_insert((at, "native"));
        self.vars.insert(name.clone(), 0);
        self.transfers.insert(name.clone(), kind);
        Ok((
            format!("{ty} v_{name}=native_{op}({args});"),
            Step::Service("native calls are", at..self.tokens[self.i - 2].start + 1),
        ))
    }
}
