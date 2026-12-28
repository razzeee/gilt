use super::{Options, Output, report, run};
use gilt::{Report, engine, syntax};
use serde_json::json;
use std::process::ExitCode;

pub(super) mod compatibility;
pub(super) mod examples;
mod prove;
pub(super) use prove::prove;

pub(super) struct Policy {
    name: &'static str,
    skipped: &'static [&'static str],
}

impl Policy {
    pub(super) fn describe(&self, out: &mut Output) {
        out.status("policy", self.name, "selected");
        for stage in self.skipped {
            out.status(stage, self.name, "skipped");
        }
    }
}

pub(super) fn policy(cmd: &str, opts: &Options) -> Option<Policy> {
    match cmd {
        "verify" if opts.has("--cli-version") => Some(Policy {
            name: "protected",
            skipped: if opts.has("--out") {
                &["exhaustive", "bounded"]
            } else {
                &["exhaustive", "bounded", "certificate", "executable"]
            },
        }),
        "prove" if opts.has("--cli-version") => Some(Policy {
            name: "symbolic",
            skipped: &[
                "examples",
                "exhaustive",
                "baseline",
                "certificate",
                "executable",
            ],
        }),
        "test" if opts.has("--cli-version") => Some(Policy {
            name: "examples",
            skipped: &["exhaustive", "proof", "baseline"],
        }),
        "build" if opts.has("--cli-version") => Some(Policy {
            name: "build",
            skipped: &["exhaustive", "bounded-exploration", "trusted-examples"],
        }),
        "check" if opts.has("--cli-version") => Some(Policy {
            name: "types",
            skipped: &["examples", "exhaustive", "proof", "baseline"],
        }),
        "exhaustive" => Some(Policy {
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
        let build = "--target --out --backend --emit --require-translation-validation --translation-timeout-ms --require-replay --replay-timeout-ms";
        let allowed = match cmd {
            "verify" => format!("--cli-version --trusted-ref --allow-compatible {build}"),
            "test" => "--cli-version --filter --exact --examples".into(),
            "build" => format!("--cli-version --baseline {build}"),
            _ => "--cli-version".into(),
        };
        let opts = Options::parse(&options, &allowed)?;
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
        if policy(cmd, &opts).is_none() {
            return Err(format!("unsupported command for --cli-version 2: {cmd}").into());
        }
        run(cmd, &opts, out)
    })
}
