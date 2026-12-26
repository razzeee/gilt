use serde::Serialize;
use std::{cell::RefCell, collections::BTreeMap, env, fs, io, process::ExitCode, time::Instant};

#[derive(Default, Serialize)]
struct Measurements {
    stages: BTreeMap<&'static str, Timing>,
    counters: BTreeMap<&'static str, u64>,
    functions: BTreeMap<String, Timing>,
}

#[derive(Default, Serialize)]
struct Timing {
    calls: u64,
    elapsed_ns: u64,
}

thread_local! {
    static ACTIVE: RefCell<Option<Measurements>> = const { RefCell::new(None) };
}

pub struct Span<'a> {
    start: Option<Instant>,
    target: Target<'a>,
}

enum Target<'a> {
    Stage(&'static str),
    Function(&'a str),
}

fn start(target: Target<'_>) -> Span<'_> {
    Span {
        start: ACTIVE.with_borrow(|p| p.is_some().then(Instant::now)),
        target,
    }
}

pub fn span(stage: &'static str) -> Span<'static> {
    start(Target::Stage(stage))
}

pub(crate) fn function(name: &str) -> Span<'_> {
    start(Target::Function(name))
}

impl Drop for Span<'_> {
    fn drop(&mut self) {
        let Some(start) = self.start else { return };
        let ns = start.elapsed().as_nanos() as u64;
        ACTIVE.with_borrow_mut(|p| {
            if let Some(p) = p {
                let timing = match self.target {
                    Target::Function(name) => p.functions.entry(name.to_owned()).or_default(),
                    Target::Stage(stage) => p.stages.entry(stage).or_default(),
                };
                timing.calls += 1;
                timing.elapsed_ns += ns;
            }
        });
    }
}

pub fn count(key: &'static str, value: usize) {
    ACTIVE.with_borrow_mut(|p| {
        if let Some(p) = p {
            *p.counters.entry(key).or_default() += value as u64;
        }
    });
}

pub fn command(tool: &str, run: impl FnOnce() -> ExitCode) -> ExitCode {
    let Some(path) = env::var_os("GILT_PROFILE").or_else(|| env::var_os("PROOF_PROFILE")) else {
        return run();
    };
    ACTIVE.with_borrow_mut(|p| *p = Some(Measurements::default()));
    let start = Instant::now();
    let status = run();
    let elapsed = start.elapsed().as_nanos() as u64;
    let measurements = ACTIVE.with(|p| p.take());
    let peak = fs::read_to_string("/proc/self/status").ok().and_then(|s| {
        s.lines().find_map(|line| {
            line.strip_prefix("VmHWM:")?
                .split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()
        })
    });
    let report = serde_json::json!({
        "schema_version": 1, "tool": tool, "passed": status == ExitCode::SUCCESS,
        "elapsed_ns": elapsed, "self_peak_rss_kib": peak, "measurements": measurements,
    });
    let result = (|| -> io::Result<()> {
        let mut file = tempfile::Builder::new()
            .prefix(tool)
            .suffix(".json")
            .tempfile_in(path)?;
        serde_json::to_writer_pretty(&mut file, &report)?;
        file.keep()?;
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("{tool}: cannot write profile: {e}");
    }
    status
}

#[test]
#[ignore = "requires Z3"]
fn repeated_proof_counts_cache_hits_without_extra_solves() {
    use crate::symbolic::{Verifier, solver_path};
    let mut verifier = Verifier::new(&solver_path());
    ACTIVE.with_borrow_mut(|p| *p = Some(Measurements::default()));
    for _ in 0..2 {
        let run = verifier.prove("fn a(x: u8) -> u8 ensures result == x; { x }", None);
        assert_eq!(run.report.status, "passed");
    }
    let m = ACTIVE.with(|p| p.take()).unwrap();
    assert_eq!(m.counters["proof.cache_hits"], 2);
    assert_eq!(m.stages["proof.solve"].calls, 1);
    assert!(m.counters["proof.cache_insert_bytes"] > 0);
}
