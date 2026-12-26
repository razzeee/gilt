use gilt::{baseline, engine, native, profile, symbolic, syntax, web};
use std::{fs, path::Path};

mod evidence;

pub fn runtime(
    source: &str,
    c: &str,
    proof: Option<serde_json::Value>,
    out: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    if out.try_exists()? {
        return Err("runtime output must be a new directory".into());
    }
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let tmp = tempfile::tempdir_in(parent)?;
    let dir = tmp.path().canonicalize()?;
    let path = dir.join("program.c");
    fs::write(&path, c)?;
    let log = dir.join("compiler.log");
    native::compile_runtime(&path, &dir.join("program"), &log)
        .map_err(|e| format!("{e}: {}", fs::read_to_string(log).unwrap_or_default()))?;
    let kind = if proof.is_some() {
        "inductive-source-proof"
    } else {
        "runtime-checks-only"
    };
    let mut report = serde_json::json!({
        "target": "native", "source_sha256": baseline::hash(source),
        "baseline_sha256": proof.as_ref().and_then(|p| p.get("baseline_sha256")),
        "evidence_kind": kind, "source_proof": proof, "executables_validated": false
    });
    evidence::write(&dir, &mut report, vec![evidence::native(&dir)?])?;
    fs::rename(dir, out)?;
    println!("{report}");
    Ok(())
}

pub fn run(args: &[String]) -> Result<bool, Box<dyn std::error::Error>> {
    let (args, view) = match args {
        [rest @ .., flag, file] if flag == "--view" => (rest, Some(file)),
        _ => (args, None),
    };
    let [
        _,
        file,
        flag,
        trusted,
        target_flag,
        target,
        out_flag,
        output,
    ] = args
    else {
        return Err(
            "expected build SOURCE --baseline FILE --target native|web|wasm|both --out DIRECTORY"
                .into(),
        );
    };
    if flag != "--baseline"
        || target_flag != "--target"
        || out_flag != "--out"
        || !matches!(target.as_str(), "native" | "web" | "wasm" | "both")
    {
        return Err("invalid build options; see --help".into());
    }
    let out = Path::new(output);
    if out.try_exists()? {
        return Err("build output must be a new directory".into());
    }
    let source = fs::read_to_string(file)?;
    if view.is_some() && (file.ends_with(".vts") || !matches!(target.as_str(), "web" | "both")) {
        return Err("--view requires a scalar web build".into());
    }
    let view = view.map(fs::read_to_string).transpose()?;
    let protected = fs::read_to_string(trusted)?;
    let mut lowered = source.as_str();
    let mut contracts = protected.as_str();
    let compiled;
    let verification;
    let mut javascript = None;
    if file.ends_with(".vts") {
        if target == "wasm" {
            return Err("wasm requires scalar gilt source".into());
        }
        let _frontend = profile::span("web.frontend");
        compiled = web::compile(&source).map_err(|e| e.message)?;
        if compiled.protected != serde_json::from_str::<serde_json::Value>(&protected)? {
            return Err("contract-changed: web baseline mismatch".into());
        }
        lowered = &compiled.lowered;
        verification = compiled.verification_contracts.to_string();
        contracts = &verification;
        javascript = Some(compiled.javascript);
    }
    let proof = symbolic::prove(lowered, Some(contracts), &symbolic::solver_path());
    if proof.report.status != "passed" {
        println!("{}", serde_json::to_string_pretty(&proof.report)?);
        return Ok(false);
    }
    let mut program = syntax::parse(lowered).map_err(|e| e.message)?;
    engine::validate(&mut program).map_err(|e| e.message)?;
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let temp = tempfile::tempdir_in(parent)?;
    let dir = temp.path().canonicalize()?;
    let mut artifacts = Vec::new();
    if target == "wasm" {
        let bytes = crate::wasm::emit(&program)?;
        profile::count("web.wasm_bytes", bytes.len());
        fs::write(dir.join("program.wasm"), bytes)?;
        artifacts.push(evidence::wasm(&dir)?);
    } else if target != "native" {
        let mut js = javascript.unwrap_or_else(|| web::emit(&program));
        if let Some(view) = &view {
            js.push_str(&web::views(&program, view)?)
        }
        profile::count("web.javascript_bytes", js.len());
        fs::write(dir.join("program.mjs"), js)?;
        artifacts.push(evidence::web(&dir)?);
    }
    if matches!(target.as_str(), "native" | "both") {
        let c = native::emit(&program)?;
        profile::count("native.c_bytes", c.len());
        let path = dir.join("program.c");
        fs::write(&path, c)?;
        let binary = dir.join("program");
        let log = dir.join("compiler.log");
        native::compile(&path, &binary, &log)
            .map_err(|e| format!("{e}: {}", fs::read_to_string(&log).unwrap_or_default()))?;
        profile::count("native.binary_bytes", fs::metadata(binary)?.len() as usize);
        artifacts.push(evidence::native(&dir)?);
    }
    let entries = program
        .functions
        .iter()
        .map(|f| &f.name)
        .collect::<Vec<_>>();
    let mut report = serde_json::json!({
        "target": target, "source_sha256": baseline::hash(&source),
        "baseline_sha256": baseline::hash(&protected), "source_proof": proof.report,
        "native_entry_order": entries, "executables_validated": false
    });
    if let Some(view) = view {
        report["view_sha256"] = serde_json::json!(baseline::hash(view));
    }
    evidence::write(&dir, &mut report, artifacts)?;
    fs::create_dir(out)?;
    if let Err(e) = fs::rename(&dir, out) {
        let _ = fs::remove_dir(out);
        return Err(e.into());
    }
    println!("{report}");
    Ok(true)
}
