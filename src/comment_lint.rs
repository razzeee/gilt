use gilt::{Diagnostic, comments};
use serde_json::json;
use std::{path::Path, process::Command};

pub fn original(path: &Path, revision: &str) -> Result<String, String> {
    let path = path.canonicalize().map_err(|e| e.to_string())?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("expected a UTF-8 filename")?;
    let git = |args: &[&str]| -> Result<String, String> {
        let output = Command::new("git")
            .current_dir(path.parent().unwrap())
            .arg("--literal-pathspecs")
            .args(args)
            .output()
            .map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
        }
        String::from_utf8(output.stdout).map_err(|e| e.to_string())
    };
    let tree = git(&[
        "rev-parse",
        "--verify",
        "--end-of-options",
        &format!("{revision}^{{tree}}"),
    ])?;
    let entry = git(&["ls-tree", "-z", tree.trim(), "--", name])?;
    if entry.is_empty() {
        return Ok(String::new());
    }
    let hash = entry
        .split_whitespace()
        .nth(2)
        .ok_or("missing Git object")?;
    git(&["cat-file", "blob", hash])
}

pub fn run(args: &[String]) -> Result<bool, Box<dyn std::error::Error>> {
    let mut revision = None;
    let mut files = Vec::new();
    let mut policy = None;
    let mut json = false;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--json" if !json => json = true,
            "--changed-since" if revision.is_none() => {
                revision = Some(it.next().ok_or("expected Git revision")?)
            }
            "--deny-comments" | "--deny-implementation-comments" if policy.is_none() => {
                policy = Some(arg == "--deny-comments")
            }
            "--" => {
                files.extend(it);
                break;
            }
            s if !s.starts_with('-') => files.push(arg),
            _ => return Err(format!("invalid lint option: {arg}").into()),
        }
    }
    let all = policy.ok_or("choose a comment policy")?;
    if files.is_empty() {
        return Err("expected at least one source file".into());
    }
    let mut diagnostics = Vec::new();
    let invalid = files
        .iter()
        .any(|file| gilt::validate_source_path(Path::new(file)).is_err());
    for file in &files {
        let path = Path::new(file);
        if invalid && gilt::validate_source_path(path).is_ok() {
            continue;
        }
        let (source, issues) = match super::read_source(path)? {
            Ok(source) => {
                let old = revision.map(|rev| original(path, rev)).transpose()?;
                let issues =
                    comments::violations(&source, old.as_deref(), all).unwrap_or_else(|d| vec![d]);
                (source, issues)
            }
            Err(error) => (error.prefix, vec![error.diagnostic]),
        };
        for d in issues {
            if !json {
                super::show_diagnostic(file, &source, &d, "error");
            }
            let Diagnostic {
                code,
                message,
                start,
                end,
                ..
            } = d;
            diagnostics
                .push(json!({"file":file,"code":code,"message":message,"start":start,"end":end}));
        }
    }
    let passed = diagnostics.is_empty();
    if json {
        println!(
            "{}",
            json!({"schema_version":1,"evidence_kind":"comment-policy","status":if passed{"passed"}else{"failed"},"diagnostics":diagnostics,"files":files.len()})
        );
    } else {
        println!(
            "Comment policy: {} files, {} errors. No proof ran.",
            files.len(),
            diagnostics.len()
        );
    }
    Ok(passed)
}
