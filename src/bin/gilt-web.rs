//! Bounded TypeScript-shaped policy compiler, reusing the existing proof engine.
use gilt::{baseline, profile, symbolic, web};
use std::{env, fs, io::Write, path::Path};

fn run() -> Result<(), String> {
    let args: Vec<_> = env::args().skip(1).collect();
    if !matches!(args.first().map(String::as_str), Some("baseline" | "build"))
        || (args[0] == "baseline" && args.len() != 2)
        || (args[0] == "build" && args.len() != 4)
    {
        return Err("usage: gilt-web baseline SOURCE | gilt-web build SOURCE TRUSTED_BASELINE NEW_OUTPUT.mjs".into());
    }
    gilt::validate_source_path(Path::new(&args[1]))?;
    let source = fs::read_to_string(&args[1]).map_err(|e| e.to_string())?;
    profile::count("web.source_bytes", source.len());
    let frontend = profile::span("web.frontend");
    let compiled = web::compile(&source).map_err(|e| serde_json::to_string(&e).unwrap())?;
    drop(frontend);
    profile::count("web.lowered_bytes", compiled.lowered.len());
    profile::count("web.javascript_bytes", compiled.javascript.len());
    let lowered = &compiled.lowered;
    if args[0] == "baseline" {
        let run = symbolic::prove(lowered, None, &symbolic::solver_path());
        if run.report.status != "passed" {
            return Err(serde_json::to_string_pretty(&run.report).unwrap());
        }
        println!(
            "{}",
            serde_json::to_string_pretty(&compiled.protected).unwrap()
        );
        return Ok(());
    }
    let baseline_check = profile::span("web.baseline");
    let protected = fs::read_to_string(&args[2]).map_err(|e| e.to_string())?;
    let expected: serde_json::Value =
        serde_json::from_str(&protected).map_err(|e| e.to_string())?;
    if expected != compiled.protected {
        return Err(
            "contract-changed: protected web signatures, records or contracts differ".into(),
        );
    }
    let scalar_baseline = serde_json::to_string(&compiled.verification_contracts).unwrap();
    drop(baseline_check);
    let run = symbolic::prove(lowered, Some(&scalar_baseline), &symbolic::solver_path());
    println!("{}", serde_json::to_string_pretty(&run.report).unwrap());
    if run.report.status != "passed" {
        return Err("verification rejected; no JavaScript published".into());
    }
    let _publish = profile::span("web.publish");
    let output = Path::new(&args[3]);
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    write!(
        file,
        "// source-sha256: {}\n// baseline-sha256: {}\n{}",
        baseline::hash(&source),
        baseline::hash(&protected),
        compiled.javascript
    )
    .map_err(|e| e.to_string())?;
    file.as_file().sync_all().map_err(|e| e.to_string())?;
    file.persist_noclobber(output).map_err(|e| e.to_string())?;
    Ok(())
}

fn main() -> std::process::ExitCode {
    use std::process::ExitCode;
    profile::command("gilt-web", || match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    })
}
