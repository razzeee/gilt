use gilt::{Report, baseline, check, chunks, engine, lsp, symbolic, syntax, workflow};
use gilt::{preview, read_source};
mod build;
mod comment_lint;
mod contract_alternatives;
mod history;
mod project;
mod translation;
mod wasm;
mod workspace;
use std::{
    env, fs,
    io::{self, Write},
    path::Path,
    process::ExitCode,
    time::Instant,
};

fn review_input(path: &str) -> io::Result<(String, Option<gilt::Diagnostic>)> {
    Ok(match read_source(Path::new(path))? {
        Ok(text) => (text, None),
        Err(error) => (error.prefix, Some(error.diagnostic)),
    })
}

fn review_pair(a: &str, b: &str) -> io::Result<[(String, Option<gilt::Diagnostic>); 2]> {
    let paths = [a, b];
    let errors = paths.map(|p| gilt::InvalidSource::path_error(Path::new(p)));
    if errors.iter().any(Option::is_some) {
        return Ok(errors.map(|error| (String::new(), error.map(|e| e.diagnostic))));
    }
    Ok([review_input(a)?, review_input(b)?])
}

fn run_symbolic(args: &[String]) -> Result<bool, Box<dyn std::error::Error>> {
    let file = args.get(1).ok_or("expected a source file")?;
    let mut baseline_file = None;
    let mut view = None;
    let mut output = None;
    let mut evidence = None;
    let mut json = false;
    let mut modular = false;
    let mut pin_dependencies = false;
    let mut index = 2;
    while index < args.len() {
        let option = args[index].as_str();
        if option == "--json" && !json {
            json = true;
        } else if option == "--modular" && !modular {
            modular = true;
        } else if option == "--pin-dependencies" && args[0] == "baseline" && !pin_dependencies {
            pin_dependencies = true;
        } else {
            let slot = match option {
                "--baseline" if args[0] == "prove" => &mut baseline_file,
                "--emit" if args[0] == "prove" => &mut evidence,
                "--out" if args[0] == "baseline" => &mut output,
                "--view" if args[0] == "baseline" => &mut view,
                _ => return Err(format!("unknown or duplicate option `{option}`").into()),
            };
            if slot.is_some() {
                return Err(format!("duplicate option `{option}`").into());
            }
            index += 1;
            *slot = Some(args.get(index).ok_or("option requires a path")?.as_str());
        }
        index += 1;
    }
    if args[0] == "baseline" && output.is_none() {
        return Err("baseline requires --out <new-file>".into());
    }
    let (input_path, input) = if let Some(path) = view
        && let Some(error) = gilt::InvalidSource::path_error(Path::new(path))
    {
        (path, Err(error))
    } else {
        (file.as_str(), read_source(Path::new(file))?)
    };
    let source = match input {
        Ok(source) => source,
        Err(error) => {
            if json {
                let mode = if modular {
                    symbolic::ProofMode::Modular
                } else {
                    symbolic::ProofMode::Inline
                };
                let report =
                    symbolic::ProofReport::source_error(error.sha256, mode, error.diagnostic);
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                show_diagnostic(input_path, &error.prefix, &error.diagnostic, "error");
            }
            return Ok(false);
        }
    };
    let protected = baseline_file.map(fs::read_to_string).transpose()?;
    let mut verifier = if modular {
        symbolic::Verifier::modular(&symbolic::solver_path())
    } else {
        symbolic::Verifier::new(&symbolic::solver_path())
    };
    let mut run = verifier.prove(&source, protected.as_deref());
    let mut diagnostic_source = (file.as_str(), source.as_str());
    let view_source;
    if let Some(directory) = evidence {
        run.save(Path::new(directory), &source, protected.as_deref())?;
    }
    if run.report.status == "passed"
        && let Some(path) = output
    {
        let program = syntax::parse(&source).unwrap();
        let snapshot = if pin_dependencies {
            baseline::pinned_snapshot(&program)
        } else {
            Ok(baseline::snapshot(&program))
        };
        let content = match (snapshot, view) {
            (Err(error), _) => Err(error),
            (Ok(snapshot), None) => Ok(serde_json::to_string_pretty(&snapshot)?),
            (Ok(snapshot), Some(view)) => {
                view_source = fs::read_to_string(view)?;
                diagnostic_source = (view, &view_source);
                match gilt::web::parse_view_module(&program, &view_source, true) {
                    Ok(bindings) => Ok(serde_json::to_string_pretty(&build::WebBaseline {
                        contracts: snapshot,
                        json_schemas: bindings.json_schemas,
                    })?),
                    Err(mut error) => {
                        if json {
                            error.message = format!("{view}: {}", error.message);
                        }
                        Err(error)
                    }
                }
            }
        };
        match content {
            Ok(content) => {
                let mut file = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(path)?;
                writeln!(file, "{content}")?;
            }
            Err(error) => {
                run.report.status = "failed";
                run.report.diagnostics.push(error);
            }
        }
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&run.report)?);
    } else {
        for function in &run.report.functions {
            println!(
                "{}: {} (admitted input exists: {}; violation exists: {})",
                function.name, function.status, function.non_vacuity, function.counterexample_query
            );
        }
        for diagnostic in &run.report.diagnostics {
            show_diagnostic(
                diagnostic_source.0,
                diagnostic_source.1,
                diagnostic,
                "error",
            );
        }
        println!(
            "{}; {} tests passed; {}",
            run.report.status, run.report.tests_passed, run.report.solver
        );
    }
    Ok(run.report.status == "passed")
}

fn show_diagnostic(file: &str, source: &str, d: &gilt::Diagnostic, level: &str) {
    let file = file.replace(char::is_control, "?");
    println!("{level}[{}]: {}", d.code, d.message);
    if let Some(inputs) = &d.counterexample {
        println!(
            "  counterexample: {}",
            serde_json::to_string(inputs).unwrap()
        );
    }
    if d.start == 0 && d.end == 0 && d.code != "syntax" {
        println!(" --> {file}");
    } else {
        let start = source.floor_char_boundary(d.start);
        let before = &source[..start];
        let line = before.bytes().filter(|&b| b == b'\n').count() + 1;
        let prefix = before.rsplit('\n').next().unwrap();
        let suffix = source[start..].split(['\r', '\n']).next().unwrap();
        let end = source.floor_char_boundary(d.end.clamp(start, start + suffix.len()));
        let column = prefix.chars().count() + 1;
        let left = prefix
            .char_indices()
            .rev()
            .nth(48)
            .map_or(0, |(i, c)| i + c.len_utf8());
        let right = suffix
            .char_indices()
            .nth(96)
            .map_or(suffix.len(), |(i, _)| i);
        let width = source[start..end.min(start + right)].chars().count().max(1);
        let leading = if left > 0 { "..." } else { "" };
        let trailing = if right < suffix.len() { "..." } else { "" };
        let prefix = &prefix[left..];
        let suffix = &suffix[..right];
        let padding = format!("{leading}{prefix}").replace(|c| c != '\t', " ");
        let gutter = " ".repeat(line.to_string().len());
        println!(" --> {file}:{line}:{column}");
        let excerpt =
            format!("{prefix}{suffix}").replace(|c: char| c != '\t' && c.is_control(), "?");
        println!("{line} | {leading}{excerpt}{trailing}");
        println!("{gutter} | {padding}{}", "^".repeat(width));
    }
    if let Some(b) = &d.branch {
        println!(
            "  guard {:?} was {}; branch {:?} returned {}",
            b.guard,
            b.condition,
            b.selected,
            serde_json::to_string(&b.result).unwrap()
        );
    }
    if let Some(help) = d.help() {
        println!("  help: {help}");
    }
}

fn emit(report: &Report, json: bool, file: &str, source: &str) {
    if json {
        println!("{}", serde_json::to_string_pretty(report).unwrap());
        return;
    }
    for function in &report.functions {
        println!(
            "{}: {} ({} admitted inputs / {} total)",
            function.name, function.status, function.admitted_inputs, function.total_inputs
        );
    }
    for diagnostic in &report.diagnostics {
        let level = if report.status == "warnings" {
            "warning"
        } else {
            "error"
        };
        show_diagnostic(file, source, diagnostic, level);
    }
    println!("{}; {} tests passed", report.status, report.tests_passed);
    if report.evidence_kind == "examples-only" {
        println!("Examples only: no universal verification was performed.");
    }
}

fn run_changes(args: &[String]) -> Result<bool, Box<dyn std::error::Error>> {
    let command = args[0].as_str();
    let mut inputs = Vec::new();
    let mut options = std::collections::BTreeMap::new();
    let mut json = false;
    let mut modular = false;
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--json" && !json {
            json = true;
        } else if args[i] == "--modular" && !modular && command != "bench-workflow" {
            modular = true;
        } else if args[i].starts_with("--") {
            let key = &args[i];
            if !["--out", "--baseline", "--rounds"].contains(&key.as_str())
                || options.contains_key(key)
            {
                return Err("unknown or duplicate option".into());
            }
            i += 1;
            options.insert(
                key.clone(),
                args.get(i).ok_or("option needs a value")?.clone(),
            );
        } else {
            inputs.push(args[i].clone());
        }
        i += 1;
    }
    let output = options.get("--out").ok_or("--out <new-file> is required")?;
    if command == "bench-workflow" {
        if inputs.len() != 1 || options.contains_key("--baseline") {
            return Err("bench-workflow expects one manifest and optional --rounds".into());
        }
        let rounds = options
            .get("--rounds")
            .map(|n| n.parse())
            .transpose()?
            .unwrap_or(3);
        let result = match workflow::checked_benchmark(
            Path::new(&inputs[0]),
            rounds,
            &symbolic::solver_path(),
        )? {
            Ok(value) => value,
            Err(error) if json => {
                let message = error.diagnostic.message;
                println!("{}", serde_json::json!({"status":"failed","error":message}));
                return Ok(false);
            }
            Err(error) => return Err(error.diagnostic.message.into()),
        };
        chunks::publish(Path::new(output), &serde_json::to_vec_pretty(&result)?)?;
        if json {
            println!("{}", serde_json::to_string_pretty(&result)?);
        } else {
            println!("{}", serde_json::to_string_pretty(&result["summaries"])?);
        }
        return Ok(true);
    }
    if options.contains_key("--rounds")
        || inputs.len() < 2
        || command == "chunk" && inputs.len() != 2
    {
        return Err(
            "chunk expects base and candidate; merge expects base and one or more chunk files"
                .into(),
        );
    }
    let second = if command == "chunk" {
        &inputs[1]
    } else {
        output
    };
    for path in [&inputs[0], second] {
        if let Some(error) = gilt::InvalidSource::path_error(Path::new(path)) {
            if json {
                let report = chunks::ChangeReport::path_error(error.diagnostic);
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                show_diagnostic(path, "", &error.diagnostic, "error");
            }
            return Ok(false);
        }
    }
    let protected = fs::read_to_string(
        options
            .get("--baseline")
            .ok_or("--baseline <trusted-file> is required")?,
    )?;
    let invalid = |file: &str, error: gilt::InvalidSource, base: Option<&str>| {
        if json {
            let report = chunks::ChangeReport::source_error(
                base.map(baseline::hash).unwrap_or(error.sha256),
                &protected,
                error.diagnostic,
            );
            println!("{}", serde_json::to_string_pretty(&report)?);
        } else {
            show_diagnostic(file, &error.prefix, &error.diagnostic, "error");
        }
        Ok(false)
    };
    let base = match read_source(Path::new(&inputs[0]))? {
        Ok(base) => base,
        Err(error) => return invalid(&inputs[0], *error, None),
    };
    let mut verifier = if modular {
        symbolic::Verifier::modular(&symbolic::solver_path())
    } else {
        symbolic::Verifier::new(&symbolic::solver_path())
    };
    let report = if command == "chunk" {
        let candidate = match read_source(Path::new(&inputs[1]))? {
            Ok(candidate) => candidate,
            Err(error) => return invalid(&inputs[1], *error, Some(&base)),
        };
        let (report, artifact) = chunks::create(&base, &candidate, &protected, &mut verifier);
        if let Some(artifact) = artifact {
            chunks::publish(Path::new(output), &serde_json::to_vec_pretty(&artifact)?)?;
        }
        report
    } else {
        let artifacts = inputs[1..]
            .iter()
            .map(
                |path| -> Result<chunks::Chunk, Box<dyn std::error::Error>> {
                    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
                },
            )
            .collect::<Result<Vec<_>, _>>()?;
        let (report, source) = chunks::merge(&base, &artifacts, &protected, &mut verifier);
        if let Some(source) = source {
            chunks::publish(Path::new(output), source.as_bytes())?;
        }
        report
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!(
            "{}; changed: {}; impacted: {}",
            report.status,
            report.applied_functions.join(", "),
            report.impacted_functions.join(", ")
        );
        for diagnostic in report
            .diagnostics
            .iter()
            .chain(report.proofs.iter().flat_map(|p| &p.diagnostics))
        {
            println!("{}: {}", diagnostic.code, diagnostic.message);
        }
    }
    Ok(report.status == "passed")
}

fn run_compare(args: &[String]) -> Result<bool, Box<dyn std::error::Error>> {
    use symbolic::quality::comparison::{Comparison, compare};
    let usage = "usage: gilt contract-compare OLD NEW --function NAME [--json]";
    let [old, new, flag, name, flags @ ..] = args else {
        return Err(usage.into());
    };
    if flag != "--function" || !(flags.is_empty() || flags == ["--json"]) {
        return Err(usage.into());
    }
    let [(old_source, old_error), (new_source, new_error)] = review_pair(old, new)?;
    let outcome = match (old_error, new_error) {
        (Some(d), _) => Comparison::invalid("old", d),
        (_, Some(d)) => Comparison::invalid("new", d),
        _ => compare(&old_source, &new_source, name, &symbolic::solver_path()),
    };
    if !flags.is_empty() {
        let mut report = serde_json::to_value(&outcome)?;
        report["old"] = old.as_str().into();
        report["new"] = new.as_str().into();
        report["function"] = name.as_str().into();
        println!("{report}");
    } else {
        print!("{name} ({old} to {new}): ");
        match &outcome {
            Comparison::Compatible => println!("compatible"),
            Comparison::Equivalent => println!("equivalent"),
            Comparison::InvalidContract {
                revision,
                reason,
                inputs,
                result,
            } => {
                print!("invalid {revision} contract: {reason}");
                if let Some(inputs) = inputs {
                    print!(" for inputs {}", serde_json::to_string(inputs)?);
                }
                if let Some(result) = result {
                    print!(" with result {}", serde_json::to_string(result)?);
                }
                println!();
            }
            Comparison::NewResult { inputs, result } => println!(
                "newly permitted result {} for inputs {}",
                serde_json::to_string(result)?,
                serde_json::to_string(inputs)?
            ),
            Comparison::LostInput { inputs } => {
                println!("lost input {}", serde_json::to_string(inputs)?)
            }
            Comparison::Incomplete {
                reason,
                revision,
                diagnostic,
            } => {
                println!("incomplete: {reason}");
                if let Some(d) = diagnostic {
                    let (file, source) = if *revision == Some("old") {
                        (old, &old_source)
                    } else {
                        (new, &new_source)
                    };
                    show_diagnostic(file, source, d, "error");
                }
            }
        }
    }
    Ok(outcome.preserves())
}

fn run_quality(args: &[String]) -> Result<bool, Box<dyn std::error::Error>> {
    use symbolic::quality::{Outcome, analyze};
    let usage = "usage: gilt contract-quality FILE [--strict] [--json]";
    let (file, flags) = args.split_first().ok_or(usage)?;
    let (mut strict, mut json) = (false, false);
    for flag in flags {
        match flag.as_str() {
            "--strict" if !strict => strict = true,
            "--json" if !json => json = true,
            _ => return Err(usage.into()),
        }
    }
    let (source, error) = review_input(file)?;
    let (functions, diagnostics) =
        match error.map_or_else(|| analyze(&source, &symbolic::solver_path()), Err) {
            Ok(findings) => (findings, vec![]),
            Err(error) => (vec![], vec![error]),
        };
    let complete = diagnostics.is_empty()
        && functions
            .iter()
            .all(|f| !matches!(f.outcome, Outcome::Incomplete { .. }));
    let rejected = strict && functions.iter().any(|f| f.has_advice());
    let status = if !complete {
        "incomplete"
    } else if rejected {
        "failed"
    } else {
        "complete"
    };
    if json {
        println!(
            "{}",
            serde_json::json!({
                "source": file, "status": status, "strict": strict,
                "functions": functions, "diagnostics": diagnostics
            })
        );
    } else {
        for diagnostic in diagnostics {
            show_diagnostic(file, &source, &diagnostic, "error");
        }
        for f in functions {
            let warn = f.has_advice();
            print!("{}: ", f.name);
            match f.outcome {
                Outcome::Multiple {
                    inputs,
                    results,
                    no_result,
                } => {
                    println!(
                        "multiple results {} for inputs {} (both replayed)",
                        serde_json::to_string(&results)?,
                        serde_json::to_string(&inputs)?
                    );
                    if let Some(missing) = no_result {
                        println!(
                            "  no safe result for inputs {}",
                            serde_json::to_string(&missing)?
                        );
                    }
                }
                Outcome::ExactlyOne => println!("exactly one safe result per admitted input"),
                Outcome::EmptyDomain => println!("empty input domain"),
                Outcome::NoResult { inputs } => println!(
                    "no safe result for inputs {}",
                    serde_json::to_string(&inputs)?
                ),
                Outcome::Incomplete { reason } => println!("incomplete: {reason}"),
            }
            if let Some(advice) = f.advice {
                println!("  result domain: {}", advice.result_domain);
                for (name, effect) in advice.influence {
                    println!("  {name}: {effect}");
                }
                if warn {
                    let label = if strict {
                        "strict policy failed"
                    } else {
                        "advice"
                    };
                    println!("  {label}: review multiple results or unused inputs");
                }
            }
            for clause in f.clauses {
                println!(
                    "  {file}: bytes {}..{}: {} {}",
                    clause.start,
                    clause.end,
                    clause.kind,
                    &source[clause.start..clause.end]
                );
            }
        }
    }
    Ok(complete && !rejected)
}

fn run() -> Result<bool, Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args == ["--version"] || args == ["-V"] {
        println!("gilt {}", env!("CARGO_PKG_VERSION"));
        return Ok(true);
    }
    if args.first().is_some_and(|s| s == "lint")
        && args.iter().any(|a| {
            matches!(
                a.as_str(),
                "--deny-implementation-comments" | "--deny-comments"
            )
        })
    {
        return comment_lint::run(&args[1..]);
    }
    if args == ["skills"] {
        print!("{}", include_str!("../skills/gilt/SKILL.md"));
        return Ok(true);
    }
    if args.is_empty() || args == ["--help"] || args == ["help"] {
        println!(
            "Project commands: init, check, test, bench, fmt, lint, verify, doc.\nUse `gilt help COMMAND`, `gilt help --json` or `gilt explain CODE`.\nRun `gilt --version` for the installed version.\nExplicit files use legacy checks unless you select --edition 1 or a new option."
        );
        println!(
            "gilt compiler\n\nUsage:\n  gilt prove <file> [--baseline <file>] [--emit <new-directory>] [--json]\n  gilt baseline <file> --out <new-file> [--view FILE] [--pin-dependencies] [--json]\n  gilt check <file> [--json]\n  gilt test <file> [--json]\n  gilt lint <file> [--json]\n  gilt fmt <file> [--check]\n  gilt bench <file> [--json]\n  gilt lsp\n\nprove: symbolic verification and tests; requires Z3 (GILT_Z3 or PATH).\ncheck/test: exhaustive verification, capped at 65,536 inputs per function."
        );
        println!(
            "\n  gilt --cli-version 2 check [path]  Check types only\n  gilt --cli-version 2 prove [path]  Prove contracts without running examples\n  gilt exhaustive [path]  Enumerate inputs without running examples"
        );
        println!(
            "\n  gilt workspace MANIFEST.json  Type-check modules and read changed indices from stdin\n  gilt preview FILE --function NAME --baseline FILE --expect SHA256 --body EXPR [--body EXPR ...] [--prove] [--no-replay] [--json]"
        );
        println!("  gilt contract-alternatives FILE --examples FILE [--json]");
        println!("  gilt contract-compare OLD NEW --function NAME [--json]");
        println!(
            "\nVerified changes:\n  gilt chunk <base> <candidate> --baseline <trusted-file> --out <new-chunk.json> [--json] [--modular]\n  gilt merge <base> <chunk.json>... --baseline <trusted-file> --out <new-source> [--json] [--modular]\n  gilt bench-workflow <manifest.json> --out <new-report.json> [--rounds 3] [--json]\n\nAdd --modular to prove, baseline, chunk or merge to verify calls through independently checked contracts."
        );
        println!(
            "\nAdditional gates:\n  gilt samples <file> [--json]  (examples only)\n  gilt native-check <file> --out <new-directory>\n  gilt validate-translation <source> <executable>  Check Linux x86-64 direct results and traps or linked LLVM comparisons for all 256 byte inputs, direct guarded u64 arithmetic with Z3, or direct tagged returns\n  gilt store <existing-directory> init <sender> <recipient>\n  gilt store <existing-directory> read\n  gilt store <existing-directory> transfer <id> <amount> <true|false>"
        );
        println!(
            "\n  gilt --cli-version 2 build [path] [--baseline FILE] [--target TARGET] --out DIRECTORY [--json|--jsonl]  File builds require --baseline\n  gilt build --list-targets\n  gilt build <source> --baseline <trusted-file> [--target native|linux-x86_64|linux-arm64|macos-arm64|macos-x86_64|windows-x86_64|windows-arm64|web|wasm|all]... [--emit exe|module|object|staticlib|sharedlib] [--backend c|llvm|direct] --out <new-directory> [--view FILE] [--require-replay FILE [--replay-timeout-ms N]] [--require-translation-validation [--translation-timeout-ms N]]\n  gilt runtime <source> [--review <trusted-build.json>] [--backend c|direct] --out <new-directory>  Native, runtime checks only\n  gilt runtime <source> --verify [--baseline <reviewed-source>] [[--backend c|direct] --out <new-directory>]  Prove numeric loops and assertions\n  gilt audit <file>\n  gilt skills  Print the bundled gilt SKILL.md"
        );
        println!(
            "  gilt runtime <source> --check  Check native C runtime code and local package imports\n  gilt runtime <source> --emit sharedlib --out <new-directory>  Linux x86-64 ABI v2, runtime checks only"
        );
        println!(
            "  gilt runtime <source> --emit module --out <new-directory>  JavaScript and Wasm, runtime checks only"
        );
        println!(
            "  std.v1.file requires the native C runtime. Use build --target web --view FILE for a pure policy with JSON bindings."
        );
        println!(
            "  gilt contract-quality <file> [--strict] [--json]  Check result existence, uniqueness and input influence with Z3"
        );
        println!(
            "\n  gilt obligation <file> --function NAME --baseline <trusted-file> (--out <new-file> | --check <bundle> | --generate <new-certificate> | --replay <certificate>) [--json]"
        );
        println!("  gilt history FILE [--json | --jsonl]  Explore search response histories");
        println!(
            "\nLinux x86-64 direct builds support tail recursion in one scalar function without requires."
        );
        println!(
            "Linux x86-64 objects and libraries accept Option and Result identity functions without requires."
        );
        println!(
            "\nFor direct scalar calls, set GILT_NATIVE_CACHE to a trusted private cache directory. GILT_NATIVE_CACHE_BYTES limits retained entries to 64 MiB by default. Set GILT_PROFILE to an existing directory to record reuse and retained bytes.\nOn Linux and macOS, set GILT_PROOF_CACHE to an absolute, trusted private directory to reuse successful build proofs."
        );
        return Ok(true);
    }
    if args[0] == "contract-compare" {
        return run_compare(&args[1..]);
    }
    if args[0] == "contract-quality" {
        return run_quality(&args[1..]);
    }
    if args[0] == "history" {
        return history::run(&args[1..]);
    }
    if args[0] == "obligation" {
        return symbolic::obligation::run(&args[1..]);
    }
    if args[0] == "workspace" && args.len() == 2 {
        return workspace::serve(Path::new(&args[1]));
    }
    if args[0] == "preview" {
        return preview::run(&args);
    }
    if args[0] == "contract-alternatives" {
        return contract_alternatives::run(&args[1..]);
    }
    if args[0] == "audit" && args.len() == 2 {
        let report = match read_source(Path::new(&args[1]))? {
            Ok(source) => gilt::audit::audit(&source),
            Err(error) => gilt::audit::Audit {
                status: "failed",
                checked: vec![],
                skipped: vec![],
                diagnostics: vec![error.diagnostic],
                hints: vec![],
            },
        };
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(report.status == "completed");
    }
    if args[0] == "validate-translation" {
        return translation::run(&args);
    }
    if args[0] == "build" {
        return build::run(&args);
    }
    if args[0] == "runtime" {
        let file = args.get(1).ok_or("expected runtime SOURCE")?;
        let mut flags = args[2..].iter();
        let mut emit = None;
        let mut review = None;
        let mut check_only = false;
        let (mut verify, mut baseline, mut out, mut backend) = (false, None, None, None);
        while let Some(flag) = flags.next() {
            let mut value = || {
                flags
                    .next()
                    .filter(|v| !v.is_empty() && !v.starts_with('-'))
                    .ok_or_else(|| format!("expected a value for {flag}"))
            };
            match flag.as_str() {
                "--verify" if !verify => verify = true,
                "--check" if !check_only => check_only = true,
                "--emit" if emit.is_none() => {
                    emit = Some(match value()?.as_str() {
                        kind @ ("sharedlib" | "module") => kind,
                        _ => return Err("expected runtime --emit sharedlib|module".into()),
                    })
                }
                "--baseline" if baseline.is_none() => baseline = Some(value()?),
                "--review" if review.is_none() => review = Some(value()?),
                "--out" if out.is_none() => out = Some(value()?),
                "--backend" if backend.is_none() => {
                    backend = Some(match value()?.as_str() {
                        "direct" => true,
                        "c" => false,
                        _ => return Err("expected runtime --backend c|direct".into()),
                    });
                }
                _ => return Err(format!("unexpected runtime option {flag}").into()),
            }
        }
        if review.is_some() && (emit.is_some() || out.is_none()) {
            return Err("runtime --review requires a native executable build".into());
        }
        if baseline.is_some() && !verify {
            return Err("runtime --baseline requires --verify".into());
        }
        if check_only && (verify || emit.is_some() || out.is_some() || backend == Some(true)) {
            return Err(
                "runtime --check requires the C backend without --out, --verify or --emit".into(),
            );
        }
        if !check_only && out.is_none() && (!verify || backend.is_some()) {
            return Err("expected runtime --out DIRECTORY".into());
        }
        if let Some(path) = baseline
            && let Some(error) = gilt::InvalidSource::path_error(Path::new(path))
        {
            show_diagnostic(path, &error.prefix, &error.diagnostic, "error");
            return Ok(false);
        }
        let runtime_source = |path: &str| -> io::Result<Option<String>> {
            let (source, error) = review_input(path)?;
            if let Some(d) = error {
                show_diagnostic(path, &source, &d, "error");
                return Ok(None);
            }
            Ok(Some(source))
        };
        let Some(source) = runtime_source(file)? else {
            return Ok(false);
        };
        let linked = gilt::runtime::packages::resolve(
            Path::new(file),
            &source,
            verify || emit.is_some() || backend == Some(true),
        )?;
        if let Some(target) = emit.or((backend == Some(true)).then_some("direct"))
            && let Some(d) = gilt::runtime::unsupported_services(&source, target)
        {
            show_diagnostic(file, &source, &d, "error");
            return Ok(false);
        }
        if let Some(kind) = emit {
            if kind == "module" && (verify || backend.is_some()) {
                return Err("runtime --emit module does not support --verify or --backend".into());
            }
            if verify || backend == Some(true) {
                return Err(
                    "runtime --emit sharedlib requires the C backend without --verify".into(),
                );
            }
            let program = match syntax::parse(&source).and_then(|mut p| {
                engine::typecheck(&mut p)?;
                if kind == "module" {
                    p.reject_floats(kind)?;
                    p.reject_strings(kind)?;
                } else {
                    p.reject_uncompiled_integers(kind)?;
                }
                Ok(p)
            }) {
                Ok(p) => p,
                Err(d) => {
                    show_diagnostic(file, &source, &d, "error");
                    return Ok(false);
                }
            };
            let out = Path::new(out.unwrap());
            if kind == "module" {
                build::modules::build(&source, &program, out)?;
            } else {
                build::records::build(&source, &program, out)?;
            }
            return Ok(true);
        }
        let reviewed = if let Some(path) = baseline {
            if fs::canonicalize(file)? == fs::canonicalize(path)? {
                return Err("runtime baseline must be a separate reviewed source".into());
            }
            let Some(reviewed) = runtime_source(path)? else {
                return Ok(false);
            };
            Some(reviewed)
        } else {
            None
        };
        let (program, graph) = if let Some((program, graph)) = linked {
            (program, Some(graph))
        } else {
            (
                match gilt::runtime::compile(&source, verify, reviewed.as_deref()) {
                    Ok(result) => result,
                    Err(d) => {
                        show_diagnostic(file, &source, &d, "error");
                        return Ok(false);
                    }
                },
                None,
            )
        };
        if check_only {
            println!(
                "{}",
                serde_json::json!({"checked":true,"imports":program.imports,"required_services":program.required_services,"dependency_graph":graph})
            );
        } else if let Some(out) = out {
            build::runtime(
                &source,
                program,
                Path::new(out),
                backend.unwrap_or(false),
                review.map(Path::new),
                graph,
            )?;
        } else {
            println!("{}", serde_json::to_string(&program.proof)?);
        }
        return Ok(true);
    }
    if args == ["lsp"] {
        lsp::serve(io::stdin().lock(), io::stdout())?;
        return Ok(true);
    }
    if args[0] == "native-check" {
        if args.len() != 4 || args[2] != "--out" {
            return Err("usage: gilt native-check <source> --out <new-directory>".into());
        }
        let source = match read_source(Path::new(&args[1]))? {
            Ok(source) => source,
            Err(error) => {
                println!(
                    "{}",
                    serde_json::json!({"status":"failed","diagnostics":[error.diagnostic]})
                );
                return Ok(false);
            }
        };
        let report = gilt::native::validate(&source, std::path::Path::new(&args[3]), None)
            .map_err(io::Error::other)?;
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(true);
    }
    if args[0] == "store" {
        use gilt::storage::{Balances, Request, Store};
        if args.len() < 3 {
            return Err("usage: gilt store <existing-directory> init <sender> <recipient> | read | transfer <id> <amount> <true|false>".into());
        }
        let directory = std::path::Path::new(&args[1]);
        let result = match args[2].as_str() {
            "init" if args.len() == 5 => {
                let balances = Balances {
                    sender: args[3].parse()?,
                    recipient: args[4].parse()?,
                };
                serde_json::to_value(Store::open(directory)?.initialize(balances)?.balances()?)?
            }
            "read" if args.len() == 3 => serde_json::to_value(Store::open(directory)?.balances()?)?,
            "transfer" if args.len() == 6 => {
                serde_json::to_value(Store::open(directory)?.transfer(Request {
                    id: args[3].clone(),
                    amount: args[4].parse()?,
                    authorized: args[5].parse()?,
                })?)?
            }
            _ => return Err("invalid store command or arguments".into()),
        };
        println!("{}", serde_json::to_string_pretty(&result)?);
        return Ok(true);
    }
    if matches!(args[0].as_str(), "prove" | "baseline") {
        return run_symbolic(&args);
    }
    if matches!(args[0].as_str(), "chunk" | "merge" | "bench-workflow") {
        return run_changes(&args);
    }
    if args.len() < 2 || args.len() > 3 {
        return Err("expected a command, file, and optional flag; see --help".into());
    }
    let command = args[0].as_str();
    let flag = args.get(2).map(String::as_str);
    if !["check", "test", "samples", "lint", "fmt", "bench"].contains(&command)
        || flag.is_some_and(|f| {
            f != if command == "fmt" {
                "--check"
            } else {
                "--json"
            }
        })
    {
        return Err("unknown command or option; see --help".into());
    }
    let source = match read_source(Path::new(&args[1]))? {
        Ok(source) => source,
        Err(error) => {
            let mut report = Report::default();
            if command == "samples" {
                report.evidence_kind = "examples-only";
            }
            report.fail(error.diagnostic);
            emit(&report, flag == Some("--json"), &args[1], &error.prefix);
            return Ok(false);
        }
    };
    if command == "fmt" {
        let (formatted, hint) = match syntax::format_with_hint(&source) {
            Ok(s) => s,
            Err(e) => {
                let mut r = Report::default();
                r.fail(e);
                emit(&r, false, &args[1], &source);
                return Ok(false);
            }
        };
        if flag == Some("--check") {
            if source != formatted {
                eprintln!("{} needs formatting", args[1]);
                if let Some(d) = hint {
                    show_diagnostic(&args[1], &source, &d, "error");
                }
                return Ok(false);
            }
        } else if source != formatted {
            fs::write(&args[1], formatted)?;
        }
        return Ok(true);
    }
    let mut report = if command == "samples" {
        gilt::examples(&source)
    } else {
        check(&source, command == "test" || command == "bench")
    };
    if command == "lint" && report.status == "passed" {
        report.diagnostics = engine::lint(&syntax::parse(&source).unwrap());
        if !report.diagnostics.is_empty() {
            report.status = "warnings";
        }
    }
    if command == "bench" && report.status == "passed" {
        let mut program = syntax::parse(&source).unwrap();
        engine::typecheck(&mut program).unwrap();
        if program.tests.is_empty() {
            return Err("bench requires at least one test workload".into());
        }
        // Initial harness: benchmark the interpreter plus contract checks, not native code.
        for _ in 0..10 {
            engine::run_tests(&program, &mut Report::default());
        }
        let iterations = 1000;
        let start = Instant::now();
        for _ in 0..iterations {
            let mut sample = Report::default();
            engine::run_tests(std::hint::black_box(&program), &mut sample);
            std::hint::black_box(sample);
        }
        let nanos = start.elapsed().as_nanos();
        if flag == Some("--json") {
            println!(
                "{}",
                serde_json::json!({"schema_version":1,"status":"passed","kind":"interpreter-tests-with-contracts","iterations":iterations,"tests_per_iteration":program.tests.len(),"elapsed_ns":nanos as u64,"ns_per_iteration":nanos as f64 / iterations as f64})
            );
        } else {
            println!(
                "Interpreter + contracts, {} tests: {:.0} ns/iteration ({iterations} iterations)",
                program.tests.len(),
                nanos as f64 / iterations as f64
            );
        }
        return Ok(true);
    }
    emit(&report, flag == Some("--json"), &args[1], &source);
    Ok(report.status == "passed")
}

fn main() -> ExitCode {
    gilt::profile::command("gilt", || {
        if let Some(exit) = project::dispatch(&env::args().skip(1).collect::<Vec<_>>()) {
            return exit;
        }
        match run() {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::from(1),
            Err(e) => {
                eprintln!("gilt: {e}");
                ExitCode::from(2)
            }
        }
    })
}
