mod feedback;
use super::send;
use crate::symbolic::{self, ProofReport, Verifier};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, Write},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{Scope, ScopedJoinHandle},
    time::{Duration, Instant},
};

struct Job<'s> {
    id: Value,
    uri: String,
    cancelled: Arc<AtomicBool>,
    worker: ScopedJoinHandle<'s, io::Result<bool>>,
}

#[derive(Default)]
pub(super) struct Proofs<'s>(Option<Job<'s>>);

impl Drop for Proofs<'_> {
    fn drop(&mut self) {
        if let Some(job) = &self.0 {
            job.cancelled.store(true, Ordering::Relaxed);
        }
    }
}

fn error(output: &Mutex<impl Write>, id: &Value, code: i32, message: &str) -> io::Result<()> {
    send(
        output,
        json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}}),
    )
}

fn status(report: &ProofReport, source: &str) -> &'static str {
    if report.status == "passed" {
        return "proved";
    }
    if report.functions.iter().any(|f| f.status == "failed") {
        return "failed";
    }
    if report
        .diagnostics
        .iter()
        .any(|d| d.code == "proof-inconclusive")
    {
        return "incomplete";
    }
    if report.diagnostics.iter().any(|d| d.code == "no-theorems") {
        return "checked";
    }
    if crate::syntax::tokenize(source, false, true).is_ok_and(|tokens| {
        tokens
            .first()
            .is_some_and(|t| matches!(t.text, "program" | "view"))
    }) {
        return "unsupported";
    }
    "blocked"
}

impl<'s> Proofs<'s> {
    pub(super) fn invalidate(&mut self, output: &Mutex<impl Write>, uri: &str) -> io::Result<()> {
        if self.0.as_ref().is_some_and(|job| job.uri == uri) {
            self.stop(output, -32801, "document changed")?;
        }
        Ok(())
    }

    pub(super) fn cancel(
        &mut self,
        output: &Mutex<impl Write>,
        id: Option<&Value>,
    ) -> io::Result<()> {
        if self
            .0
            .as_ref()
            .is_some_and(|job| id.is_none_or(|id| id == &job.id))
        {
            self.stop(output, -32800, "verification cancelled")?;
        }
        Ok(())
    }

    fn stop(&mut self, output: &Mutex<impl Write>, code: i32, message: &str) -> io::Result<()> {
        if let Some(job) = self.0.take() {
            job.cancelled.store(true, Ordering::Relaxed);
            let sent = job
                .worker
                .join()
                .map_err(|_| io::Error::other("verification worker failed"))??;
            if !sent {
                error(output, &job.id, code, message)?;
            }
        }
        Ok(())
    }

    pub(super) fn start(
        &mut self,
        scope: &'s Scope<'s, '_>,
        output: &'s Mutex<impl Write + Send>,
        id: &Value,
        params: &Value,
        documents: &BTreeMap<String, (i64, String)>,
        encoding: super::Encoding,
    ) -> io::Result<()> {
        let doc = &params["textDocument"];
        let (Some(uri), Some(version)) = (doc["uri"].as_str(), doc["version"].as_i64()) else {
            return error(output, id, -32602, "expected a document URI and version");
        };
        let Some((current, source)) = documents.get(uri) else {
            return error(output, id, -32602, "document is not open");
        };
        if *current != version {
            return error(output, id, -32801, "document version changed");
        }
        let solver = symbolic::solver_path();
        let verifier = match params.get("proofMode") {
            None => Verifier::new(&solver),
            Some(mode) if mode == "inline" => Verifier::new(&solver),
            Some(mode) if mode == "modular" => Verifier::modular(&solver),
            _ => return error(output, id, -32602, "expected inline or modular proof mode"),
        };
        self.cancel(output, None)?;
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel = cancelled.clone();
        let source = source.clone();
        let document_uri = uri.to_owned();
        let request = id.clone();
        let worker = scope.spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(30);
            let run = verifier
                .bounded(cancel.clone(), deadline)
                .prove_functions(&source, None);
            if cancel.load(Ordering::Relaxed) {
                return Ok(false);
            }
            let uri = document_uri.as_str();
            let diagnostics = feedback::diagnostics(uri, &source, encoding, &run);
            let report = run.report;
            let reply = json!({
                "jsonrpc":"2.0","id":request,
                "result":{
                    "textDocument":{"uri":uri,"version":version},"scope":"document","target":"functions",
                    "protection":"unprotected","proofMode":report.proof_mode,
                    "diagnostics":diagnostics,"replay":feedback::replay(uri,&source,report.proof_mode),
                    "status":status(&report,&source),"report":report
                }
            });
            if cancel.load(Ordering::Relaxed) {
                return Ok(false);
            }
            send(output, reply)?;
            Ok(true)
        });
        self.0 = Some(Job {
            id: id.clone(),
            uri: uri.into(),
            cancelled,
            worker,
        });
        Ok(())
    }
}
