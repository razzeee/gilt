use super::{Options, Output, report, run};
use gilt::{Report, engine, syntax};
use serde_json::json;
use std::process::ExitCode;

mod compatibility;
pub(super) mod examples;
mod prove;
pub(super) mod review;
pub(super) use prove::prove;

const BUILD_FLAGS: &str = "--target --out --backend --emit --require-translation-validation --translation-timeout-ms --require-replay --replay-timeout-ms";

pub(super) struct Policy {
    flags: &'static str,
    build: bool,
    name: &'static str,
    skipped: &'static [&'static str],
}

impl Policy {
    pub(super) fn describe(&self, opts: &Options, out: &mut Output) {
        out.status("policy", self.name, "selected");
        if self.build && !opts.has("--out") {
            for stage in ["certificate", "executable"] {
                out.status(stage, self.name, "skipped");
            }
        }
        for stage in self.skipped {
            out.status(stage, self.name, "skipped");
        }
    }
}

pub(super) fn policy(cmd: &str) -> Option<Policy> {
    match cmd {
        "verify" => Some(Policy {
            name: "protected",
            flags: "--trusted-ref --allow-compatible",
            build: true,
            skipped: &["exhaustive", "bounded"],
        }),
        "prove" => Some(Policy {
            flags: "",
            build: false,
            name: "symbolic",
            skipped: &[
                "examples",
                "exhaustive",
                "baseline",
                "certificate",
                "executable",
            ],
        }),
        "test" => Some(Policy {
            flags: "--filter --exact --examples",
            build: false,
            name: "examples",
            skipped: &["exhaustive", "proof", "baseline"],
        }),
        "build" => Some(Policy {
            flags: "--baseline",
            build: true,
            name: "build",
            skipped: &["exhaustive", "bounded-exploration", "trusted-examples"],
        }),
        "check" => Some(Policy {
            flags: "",
            build: false,
            name: "types",
            skipped: &["examples", "exhaustive", "proof", "baseline"],
        }),
        "exhaustive" => Some(Policy {
            flags: "",
            build: false,
            name: "exhaustive",
            skipped: &["examples", "proof", "baseline"],
        }),
        _ => None,
    }
}

pub(super) fn exhaustive(name: &str, source: &str, program: &syntax::Program, out: &mut Output) {
    let mut report = Report::default();
    engine::verify(program, &mut report);
    for (function, f) in program.functions.iter().zip(report.functions) {
        if f.status == "inconclusive" {
            out.exit = 3;
        }
        let total = (f.total_inputs != usize::MAX).then_some(f.total_inputs);
        let limit = engine::MAX_CASES;
        let domain = total.map_or_else(|| format!("over {limit}"), |n| n.to_string());
        let requires: Vec<_> = function.requires.iter().map(ToString::to_string).collect();
        let mut detail = format!(
            "{domain} possible inputs, {} admitted so far, limit {limit}",
            f.admitted_inputs
        );
        for condition in &requires {
            detail.push_str(&format!("\nrequires {condition}"));
        }
        out.event(json!({
            "phase":"exhaustive", "id":format!("{name}::{}", f.name), "status":f.status,
            "limit":limit, "total_inputs":total, "admitted_inputs":f.admitted_inputs,
            "requires":requires, "detail":detail
        }));
    }
    for d in &report.diagnostics {
        out.diagnostic(name, source, d, false);
    }
}

pub(super) fn dispatch(args: &[String]) -> ExitCode {
    let index = if args[0] == "--cli-version" { 2 } else { 0 };
    let cmd = args.get(index).map_or("", String::as_str);
    report(args, cmd, |out| {
        let mut options = args.to_vec();
        if cmd.is_empty() {
            return Err("expected --cli-version 2 and a command".into());
        }
        options.remove(index);
        let policy =
            policy(cmd).ok_or_else(|| format!("unsupported command for --cli-version 2: {cmd}"))?;
        let build = if policy.build { BUILD_FLAGS } else { "" };
        let allowed = format!("--cli-version {} {build}", policy.flags);
        let opts = Options::parse(&options, &allowed)?;
        opts.validate_sources(cmd)?;
        if cmd == "verify" && build.split_whitespace().any(|flag| opts.has(flag)) {
            if !opts.has("--out")
                || !(opts.has("--require-replay") || opts.has("--require-translation-validation"))
            {
                return Err("protected builds require --out and --require-replay or --require-translation-validation".into());
            }
            if opts.has("--allow-compatible") {
                return Err("protected builds require exact contract matching".into());
            }
        }
        if opts.get("--cli-version") != Some("2") {
            return Err("expected --cli-version 2".into());
        }
        if cmd == "verify" && !opts.has("--trusted-ref") {
            return Err("protected verification requires --trusted-ref REF".into());
        }
        run(cmd, &opts, out)
    })
}
