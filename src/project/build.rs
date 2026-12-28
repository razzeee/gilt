use super::{BTreeMap, BTreeSet, Options, Output, Path, PathBuf, Result, Value, fs, json};
use gilt::{baseline, symbolic::ProofReport, syntax};

fn proof(name: &str, source: &str, report: &ProofReport, out: &mut Output) {
    let program = syntax::parse(source).ok();
    let contracts = program.as_ref().map(baseline::snapshot);
    let functions = json!(contracts.as_ref().map(|b| &b.functions));
    let trust = json!(report.trust);
    let status = if super::incomplete(report) {
        out.exit = 3;
        "incomplete"
    } else if report.functions.is_empty() {
        "skipped"
    } else if program
        .as_ref()
        .is_some_and(|p| p.functions.len() == report.functions.len())
        && report.functions.iter().all(|f| f.status == "verified")
    {
        "passed"
    } else {
        "failed"
    };
    out.event(json!({
        "phase":"source-proof", "id":name, "status":status,
        "source_sha256":report.source_sha256, "baseline_sha256":report.baseline_sha256,
        "contracts":functions, "trust":trust, "solver":report.solver,
        "detail":format!("Symbolic proof over declared types and preconditions: {functions}\nTrusted: {trust}\nSource SHA-256: {}\nBaseline SHA-256: {}",report.source_sha256,report.baseline_sha256.as_deref().unwrap_or_default())
    }));
    let total = program.as_ref().map_or(0, |p| p.tests.len());
    let passed = report.tests_passed;
    let examples = if total == 0 || report.functions.is_empty() {
        "skipped"
    } else if total == passed {
        "passed"
    } else {
        "failed"
    };
    out.event(
        json!({"phase":"examples","id":name,"status":examples,"passed":passed,"total":total,
        "detail":format!("{passed} of {total} source examples passed")}),
    );
    for d in &report.diagnostics {
        out.diagnostic(name, source, d, false);
    }
}

pub(super) fn run(
    o: &Options,
    root: &Path,
    files: &BTreeSet<PathBuf>,
    project: Option<&BTreeMap<String, Value>>,
    full: bool,
    review: Option<(&str, &BTreeMap<PathBuf, String>)>,
    out: &mut Output,
) -> Result<()> {
    let dest = Path::new(o.get("--out").ok_or("expected --out DIRECTORY")?);
    if dest.is_symlink() || dest.try_exists()? {
        return Err("build output must be a new directory".into());
    }
    let target = o.get("--target").unwrap_or("native");
    out.status("target", target, "selected");
    if files.len() > 1 && o.has("--require-replay") {
        return Err("one replay certificate requires a single source".into());
    }
    if !matches!(o.get("--emit"), None | Some("exe" | "module")) {
        return Err("unsupported build output: expected --emit exe or module".into());
    }
    if o.has("--require-translation-validation")
        && (target != "native" || !matches!(o.get("--backend"), Some("direct" | "llvm")))
    {
        return Err("unsupported executable validation: select --target native with --backend direct or llvm".into());
    }
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let stage = tempfile::tempdir_in(parent)?;
    let products = stage.path().join("products");
    let baseline = stage.path().join("baseline.json");
    if let Some(contracts) = project {
        if o.has("--baseline") {
            return Err(
                "project builds use gilt.json contracts; --baseline requires a file selection"
                    .into(),
            );
        }
        if full {
            for name in contracts.keys() {
                if !files.contains(&root.join(name)) {
                    out.status("missing-source", name, "failed");
                }
            }
        }
        for file in files {
            let name = file
                .strip_prefix(root)?
                .to_str()
                .ok_or("expected UTF-8 path")?;
            if !contracts.contains_key(name) {
                out.status("missing-baseline", name, "failed");
            }
        }
        if out.exit != 0 {
            return Ok(());
        }
    }
    let unchanged = |out: &mut Output| -> Result<bool> {
        if let Some((_, hashes)) = review {
            for (path, digest) in hashes {
                if baseline::hash(fs::read(path)?) != *digest {
                    out.status(
                        "source-changed",
                        path.strip_prefix(root)?
                            .to_str()
                            .ok_or("expected UTF-8 path")?,
                        "failed",
                    );
                    return Ok(false);
                }
            }
        }
        Ok(true)
    };
    if !unchanged(out)? {
        return Ok(());
    }
    let mut artifacts = Vec::new();
    for file in files {
        let name = file
            .strip_prefix(root)?
            .to_str()
            .ok_or("expected UTF-8 path")?;
        let (trusted, product, published) = if let Some(contracts) = project {
            fs::write(&baseline, serde_json::to_vec(&contracts[name])?)?;
            let product = products.join(name);
            fs::create_dir_all(product.parent().unwrap())?;
            (
                baseline.to_str().ok_or("expected UTF-8 path")?,
                product,
                dest.join(name),
            )
        } else {
            (
                o.get("--baseline").ok_or("expected --baseline FILE")?,
                products.clone(),
                dest.to_owned(),
            )
        };
        let mut args = vec![
            "build".to_owned(),
            file.to_str().ok_or("expected UTF-8 path")?.to_owned(),
            "--baseline".into(),
            trusted.into(),
            "--out".into(),
            product.to_str().ok_or("expected UTF-8 path")?.into(),
        ];
        for (flag, value) in &o.flags {
            if matches!(
                flag.as_str(),
                "--trusted-ref"
                    | "--baseline"
                    | "--out"
                    | "--json"
                    | "--jsonl"
                    | "--edition"
                    | "--cli-version"
            ) {
                continue;
            }
            args.push(flag.clone());
            if !value.is_empty() {
                args.push(value.clone());
            }
        }
        let (passed, report) =
            crate::build::execute(&args, true, |source, r| proof(name, source, r, out))?;
        if let Some((_, hashes)) = review
            && report["source_sha256"] != hashes[file]
        {
            out.status("source-changed", name, "failed");
            return Ok(());
        }
        if let Some(replay) = report.get("replay") {
            let detail = format!(
                "Checker: {} for {}\nLimits: {}\nTrusted: {}\n{}",
                replay["checker"],
                replay["function"],
                replay["limits"],
                replay["trust"],
                replay["error"].as_str().unwrap_or_default()
            );
            out.event(json!({"phase":"certificate-replay","id":name,
                "status":report["certificate_replay"],"evidence":replay,"detail":detail}));
        } else {
            out.status(
                "certificate-replay",
                name,
                if o.has("--require-replay") {
                    "blocked"
                } else {
                    "skipped"
                },
            );
        }
        if !o.has("--require-translation-validation") || report["artifacts"].is_null() {
            out.status(
                "executable-validation",
                name,
                if o.has("--require-translation-validation") {
                    "blocked"
                } else {
                    "skipped"
                },
            );
        }
        for artifact in report["artifacts"].as_array().into_iter().flatten() {
            let mut row = artifact.clone();
            let path = published.join(artifact["path"].as_str().unwrap());
            row["path"] = json!(path);
            row["id"] = json!(path);
            row["source"] = name.into();
            if let Some((tree, _)) = review {
                row["trusted_tree"] = tree.into();
            }
            row["source_sha256"] = report["source_sha256"].clone();
            row["phase"] = "artifact".into();
            row["status"] = "built".into();
            row["entry_points"] = report["native_entry_order"].clone();
            if o.has("--require-translation-validation") {
                let mut check = row.clone();
                check["phase"] = "executable-validation".into();
                check["status"] = artifact["translation_validation"].clone();
                if matches!(
                    check["status"].as_str(),
                    Some("incomplete" | "timed-out" | "unknown")
                ) {
                    out.exit = 3;
                }
                check["detail"] = format!("Target: {} {}\nEntry points: {}\nSHA-256: {}\nInputs checked: {}\nProtocol: {}\nTrusted: {}\n{}",
                    row["target"],row["abi"],row["entry_points"],row["sha256"],
                    row["inputs_checked"],row["protocol"],row["translation_trust"],
                    row["reason"].as_str().unwrap_or_default()).into();
                out.event(check);
            }
            row["detail"] = format!(
                "Target: {} {} {}\nEntry points: {}\nSHA-256: {}",
                row["target"],
                row["backend"],
                row["abi"],
                row["entry_points"],
                row["sha256"].as_str().unwrap()
            )
            .into();
            artifacts.push(row);
        }
        if !passed {
            out.exit = out.exit.max(1);
            return Ok(());
        }
    }
    if !unchanged(out)? {
        return Ok(());
    }
    crate::build::publish(&products, dest)?;
    for row in artifacts {
        out.event(row);
    }
    Ok(())
}
