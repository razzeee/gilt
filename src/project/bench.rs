use super::*;
use gilt::native;
use std::time::Instant;

const WARMUPS: usize = 5;

fn median(sorted: &[u64]) -> f64 {
    sorted[sorted.len() / 2] as f64 / 2. + sorted[(sorted.len() - 1) / 2] as f64 / 2.
}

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
        let method = json!({"version":2,"engine":self.target,"os":env::consts::OS,"arch":env::consts::ARCH,"warmups":WARMUPS,"includes_startup":false,"workload":baseline::hash(&source[t.body.start..t.body.end])});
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
        let calls = self.count + WARMUPS;
        let timings = if self.target == "interpreter" {
            let mut raw = Vec::with_capacity(calls);
            for _ in 0..calls {
                let start = Instant::now();
                let answer =
                    engine::eval(&t.body, &engine::Env::new(), std::hint::black_box(p), false);
                let ns = start.elapsed().as_nanos() as u64;
                if !matches!(answer, Ok(engine::Value::Bool(true))) {
                    return Err("unexpected benchmark answer".into());
                }
                raw.push(ns)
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
            compiled(&self.target, p, t, calls)?
        };
        let (warmups, raw) = timings.split_at(WARMUPS);
        let mut sorted = raw.to_vec();
        sorted.sort_unstable();
        let middle = median(&sorted);
        let p95 = sorted[(self.count * 95).div_ceil(100) - 1];
        let mut detail = format!(
            "{}, {}, {WARMUPS} warmups, {} samples, median {middle} ns, p95 {p95} ns",
            self.target,
            env::consts::ARCH,
            self.count
        );
        if let Some(old) = old {
            detail.push_str(&format!(", previous median {old} ns"))
        }
        let mut row = json!({"phase":"bench","status":"passed","id":id,"method":method,"warmups_ns":warmups,"samples_ns":raw,"median_ns":middle,"p95_ns":p95,"previous_median_ns":old});
        if self.count >= 10 {
            let width = (self.count / 2).min(50);
            let window = |values: &[u64]| {
                let mut values = values.to_vec();
                values.sort_unstable();
                median(&values)
            };
            let first = window(&raw[..width]);
            let last = window(&raw[self.count - width..]);
            row["windows"] = json!({"size":width,"first_median_ns":first,"last_median_ns":last});
            detail.push_str(&format!(
                ", median of first {width}: {first} ns, last {width}: {last} ns"
            ));
        }
        row["detail"] = json!(detail);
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
        decreases_start: 0,
        decreases: None,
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
    static long long times[{count}];
    for (int i=0; i<{count}; ++i) {{
        struct timespec a,b;
        if(clock_gettime(CLOCK_MONOTONIC,&a)) return 1;
        uint64_t answer=call();
        if(clock_gettime(CLOCK_MONOTONIC,&b)||answer!=1) return 2;
        times[i]=(b.tv_sec-a.tv_sec)*1000000000LL+b.tv_nsec-a.tv_nsec;
    }}
    for (int i=0; i<{count}; ++i) printf("%lld\n",times[i]);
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
const times=new BigUint64Array({count});
for(let i=0;i<{count};++i){{
    const start=process.hrtime.bigint();
    const answer=call();
    const elapsed=process.hrtime.bigint()-start;
    if(answer!==1)throw Error('wrong benchmark result');
    times[i]=elapsed;
}}
console.log(times.join('\n'));"#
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
