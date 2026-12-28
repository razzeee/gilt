use gilt::syntax::Program;
use serde_json::{Value, json};
use std::{
    env,
    error::Error,
    io::Seek,
    path::PathBuf,
    process::Command,
    time::{Duration, Instant},
};
use wait_timeout::ChildExt;

pub(super) fn preflight_error(error: &str) {
    let report = json!({
        "status": "failed", "error": error, "source_proof": {"status":"not-run"},
        "certificate_replay": "not-run", "execution": "not-run",
        "translation_validation": "not-run", "executables_validated": false
    });
    println!("{report}");
    eprintln!(
        "source proof: not-run; certificate replay: not-run; execution: not-run; translation validation: not-run"
    );
}

#[derive(Clone, Copy)]
pub(super) struct Policy<'a> {
    path: &'a str,
    timeout_ms: u64,
}

impl<'a> Policy<'a> {
    pub(super) fn parse(
        path: Option<&'a str>,
        timeout: Option<&str>,
    ) -> Result<Option<Self>, String> {
        let Some(path) = path else {
            return if timeout.is_some() {
                Err("--replay-timeout-ms requires --require-replay".into())
            } else {
                Ok(None)
            };
        };
        let timeout_ms = timeout
            .unwrap_or("10000")
            .parse::<u64>()
            .ok()
            .filter(|ms| *ms <= 60000)
            .ok_or("expected --replay-timeout-ms between 0 and 60000")?;
        Ok(Some(Self { path, timeout_ms }))
    }

    pub(super) fn require(
        self,
        file: &str,
        trusted: &str,
        program: &Program,
        report: &mut Value,
    ) -> bool {
        report["replay"] = gilt::symbolic::obligation::replay_report();
        let result = self.check(file, trusted, program, report);
        report["replay"]["limits"]["timeout_ms"] = self.timeout_ms.into();
        let status = if let Err(error) = result {
            report["replay"]["status"] = "failed".into();
            report["replay"]["error"] = error.to_string().into();
            eprintln!("certificate replay: {error}");
            "failed"
        } else {
            "passed"
        };
        report["certificate_replay"] = status.into();
        eprintln!(
            "source proof: passed; certificate replay: {status} ({}; fragment: {}; limits: {})\nTrusted: {}",
            report["replay"]["checker"].as_str().unwrap(),
            report["replay"]["fragment"].as_str().unwrap(),
            report["replay"]["limits"],
            report["replay"]["trust"]
        );
        status == "passed"
    }

    fn check(
        self,
        file: &str,
        trusted: &str,
        program: &Program,
        report: &mut Value,
    ) -> Result<(), Box<dyn Error>> {
        let [function] = program.functions.as_slice() else {
            return Err("unsupported: replay requires exactly one Boolean function".into());
        };
        if file.ends_with(".vts") {
            return Err("unsupported: replay requires scalar gilt source".into());
        }
        report["replay"]["function"] = json!(function.name);
        let start = Instant::now();
        let timeout = Duration::from_millis(self.timeout_ms);
        let checker = if let Some(path) = env::var_os("GILT_REPLAY_CHECKER") {
            let path = PathBuf::from(path);
            if !path.is_absolute()
                || !path.is_file()
                || super::evidence::digest(&path)? != gilt::compiler_sha256()?
            {
                return Err("missing or mismatched replay checker: expected an absolute path to the same gilt binary".into());
            }
            path
        } else {
            env::current_exe()?
        };
        let mut output = tempfile::tempfile()?;
        let mut child = Command::new(checker)
            .args([
                "obligation",
                file,
                "--function",
                &function.name,
                "--baseline",
                trusted,
                "--replay",
                self.path,
                "--json",
            ])
            .stdout(output.try_clone()?)
            .spawn()
            .map_err(|e| format!("cannot start replay checker: {e}"))?;
        let status = match child.wait_timeout(timeout.saturating_sub(start.elapsed())) {
            Ok(Some(status)) => status,
            result => {
                let _ = child.kill();
                let _ = child.wait();
                result?;
                return Err("certificate replay timed out".into());
            }
        };
        if start.elapsed() >= timeout {
            return Err("certificate replay timed out".into());
        }
        output.rewind()?;
        let replay: Value = serde_json::from_reader(output)?;
        if !status.success() {
            if replay["certificate_replay"] == "failed" {
                report["replay"] = replay;
            }
            return Err(report["replay"]["error"]
                .as_str()
                .unwrap_or("checker failed")
                .into());
        }
        if replay["status"] != "replayed"
            || replay["certificate_replay"] != "passed"
            || replay["checker"] != report["replay"]["checker"]
            || replay["fragment"] != report["replay"]["fragment"]
            || replay["limits"] != report["replay"]["limits"]
            || !replay["certificate_sha256"].is_string()
            || replay["function"] != function.name
            || replay["compiler_sha256"] != json!(gilt::compiler_sha256()?)
            || replay["source_sha256"] != report["source_sha256"]
            || replay["baseline_sha256"] != report["baseline_sha256"]
        {
            return Err("checker evidence does not match the build".into());
        }
        report["replay"] = replay;
        Ok(())
    }
}
