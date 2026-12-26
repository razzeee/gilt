use gilt::{baseline, engine, native, profile, symbolic, syntax, web};
use std::{fs, path::Path};

mod evidence;
mod llvm;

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

fn available(tool: &str) -> bool {
    let executable = |path: &Path| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            path.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        }
        #[cfg(not(unix))]
        {
            path.is_file() || path.with_extension("exe").is_file()
        }
    };
    if tool.contains(std::path::is_separator) {
        return executable(Path::new(tool));
    }
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| executable(&dir.join(tool))))
}

fn list_targets() {
    let solver = symbolic::solver_path();
    let status = |tool: &str| {
        if available(tool) {
            "available"
        } else {
            "missing"
        }
    };
    println!("verification {} {solver}", status(&solver));
    println!("native exe c {} gcc", status("gcc"));
    println!("native exe llvm {} clang", status("clang"));
    if DIRECT {
        println!("native exe direct available linux-x86_64");
    }
    println!("native module unsupported");
    println!("web module javascript available");
    println!("web exe unsupported");
    println!("wasm module wasm available");
    println!("wasm exe unsupported");
}

const DIRECT: bool = cfg!(all(target_os = "linux", target_arch = "x86_64"));

struct Build<'a> {
    file: &'a str,
    trusted: &'a str,
    target: &'a str,
    backend: &'a str,
    out: &'a Path,
    view: Option<&'a str>,
}

fn parse(args: &[String]) -> Result<Build<'_>, String> {
    let [_, file, flags @ ..] = args else {
        return Err("expected build SOURCE; see --help".into());
    };
    let mut options = flags;
    let mut backend = None;
    let (mut trusted, mut target, mut emit, mut output, mut view) = (None, None, None, None, None);
    while let [flag, value, rest @ ..] = options {
        let slot = match flag.as_str() {
            "--baseline" => &mut trusted,
            "--target" => &mut target,
            "--backend" => &mut backend,
            "--emit" => &mut emit,
            "--out" => &mut output,
            "--view" => &mut view,
            _ => return Err(format!("unknown build option {flag}")),
        };
        if value.is_empty() || value.starts_with("--") || slot.replace(value.as_str()).is_some() {
            return Err(format!("invalid or repeated {flag}"));
        }
        options = rest;
    }
    if let [flag] = options {
        return Err(format!("expected a value for {flag}"));
    }
    let target = target.unwrap_or("native");
    if let Some(name) = backend
        && (target != "native" || !(matches!(name, "c" | "llvm") || DIRECT && name == "direct"))
    {
        return Err(format!("unsupported target {target} with --backend {name}"));
    }
    match (target, emit) {
        ("native", None | Some("exe"))
        | ("web" | "wasm", None | Some("module"))
        | ("both", None) => {}
        (_, Some(kind)) => return Err(format!("unsupported target {target} with --emit {kind}")),
        _ => return Err(format!("unsupported target {target}")),
    }
    Ok(Build {
        file,
        trusted: trusted.ok_or("expected --baseline FILE")?,
        target,
        backend: backend.unwrap_or("c"),
        out: Path::new(output.ok_or("expected --out DIRECTORY")?),
        view,
    })
}

pub fn run(args: &[String]) -> Result<bool, Box<dyn std::error::Error>> {
    if matches!(args, [_, flag] if flag == "--list-targets") {
        list_targets();
        return Ok(true);
    }
    let Build {
        file,
        trusted,
        target,
        backend,
        out,
        view,
    } = parse(args)?;
    if backend == "llvm" && !available("clang") {
        return Err("native llvm: missing clang".into());
    }
    if backend == "c" && matches!(target, "native" | "both") && !available("gcc") {
        return Err("native: missing gcc".into());
    }
    let solver = symbolic::solver_path();
    if !available(&solver) {
        return Err(format!("{target}: verification missing {solver}").into());
    }
    if out.try_exists()? {
        return Err("build output must be a new directory".into());
    }
    let source = fs::read_to_string(file)?;
    if view.is_some() && (file.ends_with(".vts") || !matches!(target, "web" | "both")) {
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
    let proof = symbolic::prove(lowered, Some(contracts), &solver);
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
    if backend == "llvm" {
        artifacts.push(llvm::build(&program, &dir)?);
    } else if backend == "direct" {
        let bytes = gilt::runtime::direct(&program)?;
        profile::count("native.binary_bytes", bytes.len());
        let binary = dir.join("program");
        fs::write(&binary, bytes)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(binary, fs::Permissions::from_mode(0o755))?;
        }
        artifacts.push(evidence::artifact(
            &dir,
            "program",
            "native",
            "direct",
            "x86_64-linux",
        )?);
    } else if matches!(target, "native" | "both") {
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
