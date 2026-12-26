use super::*;
use gilt::native;
use std::time::Instant;

pub struct Suite {
    target: String,
    count: usize,
    rows: BTreeMap<String, Value>,
    previous: Option<BTreeMap<String, Value>>,
}

impl Suite {
    pub fn new(o: &Options, active: bool) -> Result<Self> {
        let target = o.get("--target").unwrap_or("interpreter");
        let count = o.get("--samples").unwrap_or("30").parse()?;
        if active
            && (!matches!(target, "interpreter" | "native" | "wasm")
                || !(1..=10000).contains(&count))
        {
            return Err("expected interpreter, native or wasm and 1..10000 samples".into());
        }
        if o.has("--list") && (o.has("--save") || o.has("--compare")) {
            return Err("cannot save or compare a listing".into());
        }
        if let Some(path) = o.get("--save")
            && Path::new(path).try_exists()?
        {
            return Err("expected a new benchmark output file".into());
        }
        let previous = if let Some(path) = o.get("--compare") {
            Some(serde_json::from_slice(&fs::read(path)?)?)
        } else {
            None
        };
        Ok(Self {
            target: target.into(),
            count,
            previous,
            rows: BTreeMap::new(),
        })
    }

    pub fn measure(
        &mut self,
        id: &str,
        source: &str,
        p: &syntax::Program,
        t: &syntax::Test,
        out: &mut Output,
    ) -> Result<()> {
        let method = json!({"version":1,"engine":self.target,"os":env::consts::OS,"arch":env::consts::ARCH,"warmups":5,"includes_startup":false,"workload":baseline::hash(&source[t.body.start..t.body.end])});
        let old = if let Some(rows) = &self.previous {
            let row = rows.get(id).ok_or("missing comparison workload")?;
            if row["method"] != method {
                return Err(format!("incompatible benchmark: {id}").into());
            }
            Some(
                row["median_ns"]
                    .as_f64()
                    .filter(|v| *v >= 0.)
                    .ok_or("invalid comparison median")?,
            )
        } else {
            None
        };
        let raw = if self.target == "interpreter" {
            let mut raw = Vec::new();
            for i in 0..self.count + 5 {
                let start = Instant::now();
                let answer =
                    engine::eval(&t.body, &engine::Env::new(), std::hint::black_box(p), false);
                let ns = start.elapsed().as_nanos() as u64;
                if !matches!(answer, Ok(engine::Value::Bool(true))) {
                    return Err("unexpected benchmark answer".into());
                }
                if i >= 5 {
                    raw.push(ns)
                }
            }
            raw
        } else {
            if self.target == "wasm" {
                let proof = symbolic::Verifier::new(&symbolic::solver_path())
                    .prove_functions(source, None)
                    .report;
                if proof.status != "passed" {
                    for d in proof.diagnostics {
                        out.diagnostic(id, source, &d, false)
                    }
                    out.status("proof", id, "failed");
                    return Ok(());
                }
            }
            compiled(&self.target, p, t, self.count)?
        };
        let mut sorted = raw.clone();
        sorted.sort_unstable();
        let median = sorted[self.count / 2] as f64 / 2. + sorted[(self.count - 1) / 2] as f64 / 2.;
        let p95 = sorted[(self.count * 95).div_ceil(100) - 1];
        let mut detail = format!(
            "{}, {}, {} samples, median {median} ns, p95 {p95} ns",
            self.target,
            env::consts::ARCH,
            self.count
        );
        if let Some(old) = old {
            detail.push_str(&format!(", previous median {old} ns"))
        }
        let row = json!({"phase":"bench","status":"passed","id":id,"method":method,"samples_ns":raw,"median_ns":median,"p95_ns":p95,"previous_median_ns":old,"detail":detail});
        self.rows.insert(id.into(), row.clone());
        out.event(row);
        Ok(())
    }

    pub fn finish(self, o: &Options) -> Result<()> {
        if self
            .previous
            .is_some_and(|rows| rows.len() != self.rows.len())
        {
            return Err("comparison workload sets differ".into());
        }
        if let Some(path) = o.get("--save") {
            serde_json::to_writer_pretty(fs::File::create_new(path)?, &self.rows)?
        }
        Ok(())
    }
}

fn compiled(target: &str, p: &syntax::Program, t: &syntax::Test, count: usize) -> Result<Vec<u64>> {
    let mut p = p.clone();
    let index = p.functions.len();
    let mut name = "gilt_benchmark".to_owned();
    while p.functions.iter().any(|f| f.name == name) {
        name.push('_')
    }
    p.functions.push(syntax::Function {
        name: name.clone(),
        name_start: 0,
        header_end: 0,
        span: t.body.start..t.body.end,
        params: vec![],
        returns: syntax::Type::Bool,
        requires: vec![],
        ensures: vec![],
        body: t.body.clone(),
    });
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let mut command = if target == "native" {
        let c = dir.join("bench.c");
        let exe = dir.join("bench");
        let text = native::emit(&p)?;
        let prefix = text
            .split_once("int main(void)")
            .ok_or("missing native dispatcher")?
            .0;
        fs::write(
            &c,
            format!(
                r#"{prefix}
#include <time.h>
int main(void) {{
    uint64_t (*volatile call)(void)=f{index};
    for (int i=-5; i<{count}; ++i) {{
        struct timespec a,b;
        if(clock_gettime(CLOCK_MONOTONIC,&a)) return 1;
        uint64_t answer=call();
        if(clock_gettime(CLOCK_MONOTONIC,&b)||answer!=1) return 2;
        if(i>=0) printf("%lld\n",(b.tv_sec-a.tv_sec)*1000000000LL+b.tv_nsec-a.tv_nsec);
    }}
}}
"#
            ),
        )?;
        native::compile(&c, &exe, &dir.join("build.log")).map_err(std::io::Error::other)?;
        Command::new(exe)
    } else {
        fs::write(dir.join("bench.wasm"), crate::wasm::emit(&p)?)?;
        let mut node = Command::new("node");
        node.arg("-e").arg(format!(
            r#"
const moduleBytes=require('fs').readFileSync('bench.wasm');
const call=new WebAssembly.Instance(new WebAssembly.Module(moduleBytes)).exports[{name:?}];
for(let i=-5;i<{count};++i){{
    const start=process.hrtime.bigint();
    const answer=call();
    const elapsed=process.hrtime.bigint()-start;
    if(answer!==1)throw Error('wrong benchmark result');
    if(i>=0)console.log(elapsed.toString());
}}"#
        ));
        node
    };
    let result = command.current_dir(dir).output()?;
    if !result.status.success() {
        return Err(std::io::Error::other(format!(
            "benchmark execution failed: {} {}",
            result.status,
            String::from_utf8_lossy(&result.stderr)
        ))
        .into());
    }
    let values = String::from_utf8(result.stdout)?
        .lines()
        .map(str::parse)
        .collect::<std::result::Result<Vec<u64>, _>>()?;
    if values.len() != count {
        return Err(std::io::Error::other("missing benchmark samples").into());
    }
    Ok(values)
}
