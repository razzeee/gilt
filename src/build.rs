use gilt::{baseline, engine, native, profile, symbolic, syntax, web};
use std::{fs, path::Path, time::Duration};

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WebBaseline {
    pub contracts: baseline::Baseline,
    pub json_schemas: std::collections::BTreeMap<String, serde_json::Value>,
}

mod arm64;
mod arm64_library;
mod dll;
mod dylib;
mod elf;
mod evidence;
mod llvm;
mod macos;
pub(crate) mod modules;
mod object;
pub(crate) mod records;
mod replay;
mod sharedlib;
mod staticlib;
mod windows;

fn byte_entry<'a>(
    program: &'a syntax::Program,
    target: &str,
) -> Result<(&'a syntax::Function, gilt::ir::ByteFunction<'a>), String> {
    let [function] = program.functions.as_slice() else {
        return Err(format!("{target} requires one byte function"));
    };
    if let Some(condition) = function.requires.first() {
        return Err(format!(
            "{target} accepts no preconditions: unsupported requires in `{}` at bytes {}..{}",
            function.name, condition.start, condition.end
        ));
    }
    let byte = gilt::ir::ByteFunction::lower(function).ok_or_else(|| {
        format!("{target} requires a unary u8 function with only arithmetic and no preconditions")
    })?;
    Ok((function, byte))
}

pub fn runtime(
    source: &str,
    program: gilt::runtime::Compilation,
    out: &Path,
    direct: bool,
    review: Option<&Path>,
    graph: Option<serde_json::Value>,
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
    let simultaneous_store =
        program.binding.is_some() && program.required_services.contains(&"store");
    let limits = std::collections::BTreeMap::from([
        ("handles", 2),
        ("allocations", 1 + u64::from(simultaneous_store)),
        ("pending_bytes", u64::MAX),
        ("transfers", 1),
    ]);
    let artifact = if direct {
        if !DIRECT {
            return Err("runtime --backend direct requires Linux x86-64".into());
        }
        direct_program(&dir, gilt::runtime::direct_runtime(source)?)?
    } else {
        let path = dir.join("program.c");
        fs::write(&path, program.code)?;
        let log = dir.join("compiler.log");
        native::compile_runtime_with_limits(
            &path,
            &dir.join("program"),
            &log,
            &limits,
            program.required_services.contains(&"http"),
            program.binding.as_ref(),
        )
        .map_err(|e| format!("{e}: {}", fs::read_to_string(log).unwrap_or_default()))?;
        evidence::native(&dir)?
    };
    let proof = program.proof;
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
    if let Some(graph) = graph {
        report["dependency_graph"] = graph;
    }
    if !program.imports.is_empty() || report.get("dependency_graph").is_some() {
        report["imports"] = program.imports.into();
        report["required_services"] = program.required_services.into();
        if !direct {
            report["io_limits"] = serde_json::to_value(limits)?;
        }
    }
    if let Some(path) = review {
        let text = fs::read_to_string(path)?;
        let trusted: serde_json::Value = serde_json::from_str(&text)?;
        for key in [
            "source_sha256",
            "dependency_graph",
            "imports",
            "required_services",
            "io_limits",
            "evidence_kind",
            "baseline_sha256",
        ] {
            if trusted.get(key) != report.get(key) {
                return Err(format!("runtime review mismatch in {key}: restore the reviewed source and build settings").into());
            }
        }
        if trusted["compiler_sha256"] != gilt::compiler_sha256()?
            || trusted["artifacts"][0]["backend"] != artifact["backend"]
            || trusted["artifacts"][0]["abi"] != artifact["abi"]
        {
            return Err("runtime review requires the reviewed compiler, backend and ABI".into());
        }
        report["review_sha256"] = baseline::hash(&text).into();
    }
    evidence::write(&dir, &mut report, vec![artifact])?;
    fs::rename(dir, out)?;
    println!("{report}");
    Ok(())
}

fn direct_program(dir: &Path, bytes: Vec<u8>) -> std::io::Result<serde_json::Value> {
    profile::count("native.binary_bytes", bytes.len());
    let binary = dir.join("program");
    fs::write(&binary, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(binary, fs::Permissions::from_mode(0o755))?;
    }
    evidence::artifact(
        dir,
        "program",
        "native",
        "direct",
        gilt::runtime::DIRECT_ABI,
    )
}

fn available(tool: &str) -> bool {
    tool_path(tool).is_some()
}

pub(crate) fn tool_path(tool: &str) -> Option<std::path::PathBuf> {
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
        return executable(Path::new(tool)).then(|| tool.into());
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(tool))
        .find(|path| executable(path))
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
        println!("linux-x86_64 alias native");
        println!("native exe direct available linux-x86_64");
        println!("native object direct available linux-x86_64");
        println!("native staticlib direct available linux-x86_64");
        println!("native sharedlib direct available linux-x86_64");
        println!("native sharedlib c {} gcc", status("gcc"));
        println!("native sharedlib llvm {} clang", status("clang"));
    } else {
        let platform = host(std::env::consts::OS, std::env::consts::ARCH);
        if platform != "unknown" {
            println!("native exe direct available {platform}");
            if platform == "linux-arm64" {
                println!("native object direct available {platform}");
                println!("native sharedlib direct available {platform}");
            }
        }
    }
    println!("native module unsupported");
    for platform in PLATFORMS {
        println!("{platform} exe direct available");
        if platform == "linux-arm64" {
            println!("{platform} object direct available");
            println!("{platform} sharedlib direct available");
        }
        println!("{platform} module unsupported");
    }
    for (target, tools) in sharedlib::TOOLS {
        let missing = tools
            .into_iter()
            .filter(|tool| !available(tool))
            .collect::<Vec<_>>();
        let host = host(std::env::consts::OS, std::env::consts::ARCH);
        for alias in std::iter::once(target).chain((target == host).then_some("native")) {
            if missing.is_empty() {
                println!("{alias} sharedlib llvm available {}", tools.join(" "));
            } else {
                println!("{alias} sharedlib llvm missing {}", missing.join(" "));
            }
        }
    }
    println!("web module javascript available");
    println!("web exe unsupported");
    println!("wasm module wasm available");
    println!("wasm exe unsupported");
}

const DIRECT: bool = cfg!(all(target_os = "linux", target_arch = "x86_64"));
const PLATFORMS: [&str; 5] = [
    "linux-arm64",
    "macos-arm64",
    "macos-x86_64",
    "windows-x86_64",
    "windows-arm64",
];

pub(crate) struct Build<'a> {
    pub file: &'a str,
    pub trusted: &'a str,
    pub out: &'a Path,
    pub view: Option<&'a str>,
    pub plan: Plan<'a>,
}

#[derive(Clone)]
pub(crate) struct Plan<'a> {
    targets: Vec<&'static str>,
    backend: &'a str,
    library: Option<&'a str>,
    validation: Option<Duration>,
    replay: Option<replay::Policy<'a>>,
}

pub(crate) fn current_host() -> &'static str {
    host(std::env::consts::OS, std::env::consts::ARCH)
}

fn parse(args: &[String]) -> Result<Build<'_>, String> {
    parse_host(args, current_host())
}

fn host(os: &str, arch: &str) -> &'static str {
    match (os, arch) {
        ("linux", "aarch64") => "linux-arm64",
        ("linux", "x86_64") => "linux-x86_64",
        ("macos", "aarch64") => "macos-arm64",
        ("macos", "x86_64") => "macos-x86_64",
        ("windows", "x86_64") => "windows-x86_64",
        ("windows", "aarch64") => "windows-arm64",
        _ => "unknown",
    }
}

fn parse_host<'a>(args: &'a [String], host: &str) -> Result<Build<'a>, String> {
    let [_, file, flags @ ..] = args else {
        return Err("expected build SOURCE; see --help".into());
    };
    let mut options = flags;
    let mut backend = None;
    let (mut trusted, mut emit, mut output, mut view) = (None, None, None, None);
    let mut requested = Vec::new();
    let mut require_validation = false;
    let mut timeout = None;
    let mut replay = None;
    let mut replay_timeout = None;
    while let [flag, tail @ ..] = options {
        if flag == "--require-translation-validation" {
            if require_validation {
                return Err(format!("repeated {flag}"));
            }
            require_validation = true;
            options = tail;
            continue;
        }
        let [value, rest @ ..] = tail else {
            return Err(format!("expected a value for {flag}"));
        };
        options = rest;
        if value.is_empty() || value.starts_with("--") {
            return Err(format!("expected a value for {flag}"));
        }
        let slot = match flag.as_str() {
            "--baseline" => &mut trusted,
            "--require-replay" => &mut replay,
            "--replay-timeout-ms" => &mut replay_timeout,
            "--backend" => &mut backend,
            "--translation-timeout-ms" => &mut timeout,
            "--target" => {
                if value == "both" {
                    return Err(
                        "--target both was removed; use --target native --target web".into(),
                    );
                }
                requested.push(value.as_str());
                continue;
            }
            "--emit" => &mut emit,
            "--out" => &mut output,
            "--view" => &mut view,
            _ => return Err(format!("unknown build option {flag}")),
        };
        if slot.replace(value.as_str()).is_some() {
            return Err(format!("invalid or repeated {flag}"));
        }
    }
    let plan = plan(
        host,
        requested,
        backend,
        emit,
        (require_validation, timeout),
        (replay, replay_timeout),
    )?;
    Ok(Build {
        file,
        trusted: trusted.ok_or("expected --baseline FILE")?,
        plan,
        out: Path::new(output.ok_or("expected --out DIRECTORY")?),
        view,
    })
}

pub(crate) fn plan<'a>(
    host: &str,
    mut requested: Vec<&str>,
    backend: Option<&'a str>,
    emit: Option<&'a str>,
    (require_validation, timeout): (bool, Option<&str>),
    (replay, replay_timeout): (Option<&'a str>, Option<&str>),
) -> Result<Plan<'a>, String> {
    let validation = match (require_validation, timeout) {
        (false, None) => None,
        (false, Some(_)) => {
            return Err(
                "--translation-timeout-ms requires --require-translation-validation".into(),
            );
        }
        (true, None) => Some(Duration::MAX),
        (true, Some(ms)) => Some(Duration::from_millis(
            ms.parse().map_err(|_| "invalid --translation-timeout-ms")?,
        )),
    };
    if requested.is_empty() {
        requested.push("native");
    }
    let shared = emit == Some("sharedlib");
    let library = emit.filter(|kind| matches!(*kind, "object" | "staticlib" | "sharedlib"));
    let local_x86 = host == "linux-x86_64";
    let resolve = !local_x86 && (library.is_some() || backend == Some("direct"));
    let prefer_native =
        local_x86 || (!resolve && (requested.contains(&"native") || requested.contains(&"all")));
    let mut supported = vec![
        (
            "native",
            library.filter(|_| local_x86).unwrap_or("exe"),
            false,
        ),
        ("web", "module", false),
        ("wasm", "module", false),
    ];
    let llvm_shared =
        |platform: &str| shared && sharedlib::TOOLS.iter().any(|(t, _)| *t == platform);
    supported.extend(PLATFORMS.map(|platform| {
        let kind = match platform {
            "linux-arm64" => library.filter(|kind| *kind != "staticlib").unwrap_or("exe"),
            _ if llvm_shared(platform) => "sharedlib",
            _ => "exe",
        };
        (platform, kind, false)
    }));
    for target in requested {
        let mut matched = false;
        for &mut (name, kind, ref mut selected) in &mut supported {
            let include = if name == "native" && resolve || name == host && prefer_native {
                false
            } else {
                target == "all"
                    || name == target
                    || (target == "native" && name == host)
                    || (host != "unknown" && target == host && name == "native" && prefer_native)
            };
            if include && emit.is_none_or(|output| output == kind) {
                matched = true;
                *selected = true;
            }
        }
        if !matched {
            return Err(match emit {
                Some(kind) => format!("unsupported target {target} with --emit {kind}"),
                None => format!("unsupported target {target}"),
            });
        }
    }
    let targets: Vec<_> = supported
        .into_iter()
        .filter_map(|(name, _, selected)| selected.then_some(name))
        .collect();
    let uses_llvm = targets.iter().any(|target| llvm_shared(target));
    let llvm_library = targets.iter().all(|target| llvm_shared(target));
    let native_library = shared && targets == ["native"] && matches!(backend, Some("c" | "llvm"));
    if let Some(kind) = library
        && !uses_llvm
        && !native_library
        && backend.is_some_and(|name| name != "direct")
    {
        return Err(format!(
            "{} --emit {kind} requires --backend direct",
            targets.join(",")
        ));
    }
    if let Some(name) = backend
        && !targets.iter().all(|target| match *target {
            "web" | "wasm" => false,
            "native" if native_library => true,
            "native" if library.is_none() => {
                matches!(name, "c" | "llvm") || (local_x86 && name == "direct")
            }
            _ if llvm_shared(target) => name == "llvm",
            _ => name == "direct",
        })
    {
        let target = targets.join(",");
        return Err(format!("unsupported target {target} with --backend {name}"));
    }
    Ok(Plan {
        targets,
        backend: backend.unwrap_or(if llvm_library {
            "llvm"
        } else if library.is_some() {
            "direct"
        } else {
            "c"
        }),
        library,
        validation,
        replay: replay::Policy::parse(replay, replay_timeout)?,
    })
}

#[test]
fn host_aliases_select_a_single_backend() {
    for (os, arch, target) in [
        ("linux", "aarch64", "linux-arm64"),
        ("macos", "aarch64", "macos-arm64"),
        ("windows", "x86_64", "windows-x86_64"),
    ] {
        let parse = |flags: &[&str]| {
            let args = ["build", "policy", "--baseline", "trusted", "--out", "app"]
                .iter()
                .chain(flags)
                .map(|s| s.to_string())
                .collect::<Vec<_>>();
            let build = parse_host(&args, host(os, arch)).unwrap();
            (build.plan.targets, build.plan.backend.to_owned())
        };
        assert_eq!(
            parse(&["--target", target, "--target", "native"]),
            (vec!["native"], "c".into())
        );
        assert_eq!(
            parse(&[
                "--target",
                "native",
                "--target",
                target,
                "--backend",
                "direct"
            ]),
            (vec![target], "direct".into())
        );
        assert_eq!(
            parse(&["--emit", "sharedlib"]),
            (
                vec![target],
                if os == "linux" { "direct" } else { "llvm" }.into()
            )
        );
        if os == "linux" {
            assert_eq!(
                parse(&["--emit", "object"]),
                (vec![target], "direct".into())
            );
        }
    }
}

pub fn run(args: &[String]) -> Result<bool, Box<dyn std::error::Error>> {
    if matches!(args, [_, flag] if flag == "--list-targets") {
        list_targets();
        return Ok(true);
    }
    let build = parse(args).inspect_err(|error| {
        if args.iter().any(|arg| arg == "--require-replay") {
            replay::preflight_error(error);
        }
    })?;
    let (passed, report) = execute(build, false, |_, _| {})?;
    if report["source_proof"]["status"] != "passed" && report.get("certificate_replay").is_none() {
        println!("{}", serde_json::to_string_pretty(&report["source_proof"])?);
    } else {
        println!("{report}");
    }
    Ok(passed)
}

fn preflight(
    build: &Build<'_>,
    selection: &str,
    solver: &str,
    versioned: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let targets = build.plan.targets.as_slice();
    let backend = build.plan.backend;
    let library = build.plan.library;
    if library == Some("sharedlib") {
        for (target, tools) in sharedlib::TOOLS {
            if targets.contains(&target) {
                for tool in tools {
                    if !available(tool) {
                        return Err(format!("{target} sharedlib llvm: missing {tool}").into());
                    }
                }
            }
        }
    }
    if backend == "llvm" && targets == ["native"] && !available("clang") {
        return Err("native llvm: missing clang".into());
    }
    if backend == "c" && targets.contains(&"native") && !available("gcc") {
        return Err("native: missing gcc".into());
    }
    if !available(solver) {
        let error = format!("{selection}: verification missing {solver}");
        if !versioned && build.plan.replay.is_some() {
            replay::preflight_error(&error);
        }
        return Err(error.into());
    }
    if build.out.is_symlink() || build.out.try_exists()? {
        return Err("build output must be a new directory".into());
    }
    Ok(())
}

pub(crate) fn execute(
    build: Build<'_>,
    versioned: bool,
    proof_result: impl FnOnce(&str, &symbolic::ProofReport),
) -> Result<(bool, serde_json::Value), Box<dyn std::error::Error>> {
    let selection = build.plan.targets.join(",");
    if !versioned {
        eprintln!("targets: {selection}");
    }
    let solver = symbolic::solver_path();
    let input = match std::iter::once(build.file)
        .chain(build.view)
        .find_map(|path| gilt::InvalidSource::path_error(Path::new(path)))
    {
        Some(error) => Err(error),
        None => {
            preflight(&build, &selection, &solver, versioned)?;
            crate::read_source(Path::new(build.file))?
        }
    };
    let Build {
        file,
        trusted,
        plan:
            Plan {
                targets,
                backend,
                library,
                validation,
                replay,
            },
        out,
        view,
    } = build;
    let failed_proof = |mut report: serde_json::Value, status: &str| {
        if replay.is_some() {
            report["certificate_replay"] = "not-run".into();
            eprintln!(
                "source proof: {status}; certificate replay: not-run; execution: not-run; translation validation: not-run"
            );
            report["execution"] = "not-run".into();
            report["translation_validation"] = "not-run".into();
        }
        (false, report)
    };
    let source = input.and_then(|source| {
        if targets.contains(&"web")
            && source.contains("program")
            && let Some(diagnostic) = gilt::runtime::unsupported_services(&source, "web")
        {
            return Err(Box::new(gilt::InvalidSource {
                sha256: baseline::hash(&source),
                prefix: source,
                diagnostic,
            }));
        }
        Ok(source)
    });
    let source = match source {
        Ok(source) => source,
        Err(error) => {
            let proof = symbolic::ProofReport::source_error(
                error.sha256,
                symbolic::ProofMode::Inline,
                error.diagnostic,
            );
            proof_result(&error.prefix, &proof);
            let report = serde_json::json!({
                "target": selection, "targets": targets, "source_sha256": proof.source_sha256,
                "source_proof": proof, "executables_validated": false
            });
            return Ok(failed_proof(report, proof.status));
        }
    };
    let c_library = library == Some("sharedlib") && backend == "c";
    if view.is_some() && (file.ends_with(".vts") || (!targets.contains(&"web") && !c_library)) {
        return Err("--view requires a scalar web build or native C shared library".into());
    }
    let view = view
        .map(|path| fs::read_to_string(path).map(|source| (path, source)))
        .transpose()?;
    let protected = fs::read_to_string(trusted)?;
    let mut lowered = source.as_str();
    let mut contracts = protected.as_str();
    let compiled;
    let verification;
    let mut javascript = None;
    let mut reviewed_schemas = None;
    if file.ends_with(".vts") {
        if targets.contains(&"wasm") {
            return Err("wasm requires scalar gilt source".into());
        }
        if let Some(target) = PLATFORMS.iter().find(|t| targets.contains(t)) {
            return Err(format!("{target} requires scalar gilt source").into());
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
    } else if let Ok(review) = serde_json::from_str::<WebBaseline>(&protected) {
        if view.is_none() {
            return Err("contract-changed: reviewed web baseline requires --view".into());
        }
        verification = serde_json::to_string(&review.contracts)?;
        contracts = &verification;
        reviewed_schemas = Some(review.json_schemas);
    }
    let target = match (targets.as_slice(), backend, library) {
        (["web"], _, _) => symbolic::BuildTarget::JavaScript,
        (["native"], "c", Some("sharedlib")) => symbolic::BuildTarget::NativeCLibrary,
        (["native"], "c", _) => symbolic::BuildTarget::NativeC,
        (["native"], "llvm", _) => symbolic::BuildTarget::NativeLlvm,
        (["native"], "direct", None) => symbolic::BuildTarget::NativeDirect,
        (["native"], "direct", Some(_)) => symbolic::BuildTarget::NativeLibrary,
        (["wasm"] | ["web", "wasm"], _, None) => symbolic::BuildTarget::Wasm,
        _ => symbolic::BuildTarget::Other,
    };
    let proof = symbolic::prove_build_for(
        lowered,
        contracts,
        &solver,
        &format!(
            "{selection}:{backend}:{library:?}:{validation:?}:{}",
            baseline::hash(&protected)
        ),
        target,
    );
    proof_result(lowered, &proof.report);
    let mut report = serde_json::json!({
        "target": selection, "targets": targets, "source_sha256": baseline::hash(&source),
        "baseline_sha256": baseline::hash(&protected), "source_proof": proof.report,
        "executables_validated": false
    });
    if proof.report.status != "passed" {
        return Ok(failed_proof(report, proof.report.status));
    }
    let mut program = syntax::parse(lowered).map_err(|e| e.message)?;
    engine::validate(&mut program).map_err(|e| e.message)?;
    report["certificate_replay"] = "not-run".into();
    if let Some(policy) = replay
        && !policy.require(file, trusted, &program, &mut report)
    {
        eprintln!("execution: not-run; translation validation: not-run");
        report["execution"] = "not-run".into();
        report["translation_validation"] = "not-run".into();
        return Ok((false, report));
    }
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let temp = tempfile::tempdir_in(parent)?;
    let dir = temp.path().canonicalize()?;
    let mut artifacts = Vec::new();
    let bindings = if let Some((path, source)) = &view {
        let bindings = if c_library {
            if reviewed_schemas.is_none() {
                return Err("native JSON requires a baseline created with --view".into());
            }
            web::native_json_module(&program, source)
        } else {
            web::parse_view_module(&program, source, targets.len() == 1)
        }
        .map_err(|e| format!("{path}: {} at byte {}..{}", e.message, e.start, e.end))?;
        if let Some(reviewed) = reviewed_schemas {
            bindings
                .check_json_schemas(&reviewed)
                .map_err(|detail| format!("{path}: contract-changed: {detail}"))?;
        }
        if !bindings.string_exports.is_empty() {
            report["runtime_only_strings"] = serde_json::json!(bindings.string_exports);
        }
        if !bindings.json_exports.is_empty() {
            report["runtime_only_json"] = serde_json::json!(bindings.json_exports);
        }
        Some(bindings)
    } else {
        None
    };
    if targets.contains(&"web") {
        let mut js = match javascript {
            Some(js) => js,
            None => web::emit(&program).map_err(|e| e.message)?,
        };
        if let Some(bindings) = &bindings {
            js.push_str(&bindings.javascript);
        }
        profile::count("web.javascript_bytes", js.len());
        fs::write(dir.join("program.mjs"), js)?;
        artifacts.push(evidence::web(&dir)?);
    }
    if c_library {
        let (source, header) = match bindings {
            Some(bindings) => bindings.emit_json_library(&program)?,
            None => native::emit_library(&program)?,
        };
        let path = dir.join("program.c");
        let log = dir.join("compiler.log");
        fs::write(&path, source)?;
        fs::write(dir.join("program.h"), header)?;
        native::compile_library(&path, &dir.join("libprogram.so"), &log)
            .map_err(|e| format!("{e}: {}", fs::read_to_string(&log).unwrap_or_default()))?;
        for file in ["libprogram.so", "program.h"] {
            artifacts.push(evidence::artifact(
                &dir,
                file,
                "native",
                "c",
                "x86_64-linux-sysv-gilt-c-v1",
            )?);
        }
    } else if library == Some("sharedlib") && targets == ["native"] && backend == "llvm" {
        artifacts.extend(llvm::sharedlib(&program, &dir)?);
    } else if library == Some("sharedlib") && targets.contains(&"native") {
        artifacts.extend(object::sharedlib(&program, &dir)?);
    } else if library == Some("staticlib") {
        artifacts.extend(staticlib::build(&program, &dir)?);
    } else if library == Some("object") && targets.contains(&"native") {
        artifacts.extend(object::build(&program, &dir)?);
    } else if backend == "llvm" && targets.contains(&"native") {
        artifacts.push(llvm::build(&program, &dir)?);
    } else if backend == "direct" && targets.contains(&"native") {
        artifacts.push(direct_program(&dir, gilt::runtime::direct(&program)?)?);
    } else if targets.contains(&"native") {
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
    if targets.contains(&"wasm") {
        let bytes = crate::wasm::emit(&program)?;
        profile::count("web.wasm_bytes", bytes.len());
        fs::write(dir.join("program.wasm"), bytes)?;
        artifacts.push(evidence::wasm(&dir)?);
    }
    for (target, abi) in [
        ("linux-arm64", "aarch64-linux"),
        ("macos-arm64", "aarch64-apple-darwin"),
        ("macos-x86_64", "x86_64-apple-darwin"),
    ] {
        if !targets.contains(&target) {
            continue;
        }
        if let Some(kind) = library {
            if target == "macos-arm64" {
                artifacts.extend(dylib::build(&program, &dir, targets.len() > 1)?);
            } else {
                artifacts.extend(arm64_library::build(
                    &program,
                    &dir,
                    targets.len() > 1,
                    kind,
                )?);
            }
            continue;
        }
        let path = if targets.len() == 1 {
            "program".to_string()
        } else {
            fs::create_dir(dir.join(target))?;
            format!("{target}/program")
        };
        if target == "macos-x86_64" {
            macos::x86_64::emit(&program, &dir.join(&path))?;
        } else {
            arm64::emit(&program, &dir.join(&path), target)?;
        }
        artifacts.push(evidence::artifact(&dir, &path, target, "direct", abi)?);
    }
    for target in ["windows-x86_64", "windows-arm64"] {
        if !targets.contains(&target) {
            continue;
        }
        if library == Some("sharedlib") {
            artifacts.extend(dll::build(&program, &dir, targets.len() > 1)?);
        } else {
            artifacts.push(windows::build(&program, &dir, targets.len() > 1, target)?);
        }
    }
    let entries = program
        .functions
        .iter()
        .map(|f| &f.name)
        .collect::<Vec<_>>();
    report["native_entry_order"] = serde_json::json!(entries);
    if let Some((_, view)) = view {
        report["view_sha256"] = serde_json::json!(baseline::hash(view));
    }
    let mut passed = true;
    for artifact in &mut artifacts {
        artifact["certificate_replay"] = report["certificate_replay"].clone();
        if let Some(timeout) = validation {
            artifact["source_proof"] = "passed".into();
            let bytes = fs::read(dir.join(artifact["path"].as_str().unwrap()))?;
            passed &= crate::translation::validate(&program, &bytes, artifact, timeout);
        }
    }
    if validation.is_some() {
        report["executables_validated"] = passed.into();
    }
    if replay.is_some() {
        for artifact in &artifacts {
            eprintln!(
                "{}: execution: {}; translation validation: {}",
                artifact["path"].as_str().unwrap(),
                artifact["execution"].as_str().unwrap(),
                artifact["translation_validation"].as_str().unwrap()
            );
        }
    }
    evidence::write(&dir, &mut report, artifacts)?;
    if !passed {
        return Ok((false, report));
    }
    publish(&dir, out)?;
    Ok((true, report))
}

pub(crate) fn publish(dir: &Path, out: &Path) -> std::io::Result<()> {
    #[cfg(any(target_os = "linux", target_vendor = "apple"))]
    {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        renameat_with(CWD, dir, CWD, out, RenameFlags::NOREPLACE)?;
    }
    #[cfg(not(any(target_os = "linux", target_vendor = "apple")))]
    fs::rename(dir, out)?;
    Ok(())
}
