mod feedback;
use super::{documents::file_path, send, snapshot::Snapshot};
use crate::symbolic::{self, ProofReport, Verifier};
use serde_json::{Value, json};
use std::{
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
    snapshot: Arc<Snapshot>,
    cancelled: Arc<AtomicBool>,
    worker: ScopedJoinHandle<'s, io::Result<Outcome>>,
}

enum Outcome {
    Cancelled,
    Invalidated,
    Published(Value),
}

fn clear(output: &Mutex<impl Write>, document: &Value) -> io::Result<()> {
    send(
        output,
        json!({"jsonrpc":"2.0","method":"gilt/verificationInvalidated","params":{"textDocument":document}}),
    )
}

#[derive(Default)]
pub(super) struct Proofs<'s>(Option<Job<'s>>);

impl Drop for Proofs<'_> {
    fn drop(&mut self) {
        if let Some(job) = &self.0 {
            job.cancelled.store(true, Ordering::Relaxed);
            job.worker.thread().unpark();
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
        if let Some(job) = &self.0 {
            if job.uri == uri {
                self.stop(output, -32801, "document changed")?;
            } else if job.snapshot.includes(uri)
                || file_path(uri)
                    .zip(file_path(&job.uri))
                    .is_some_and(|(changed, verified)| changed == verified)
            {
                self.inputs_changed(output)?;
            }
        }
        Ok(())
    }

    fn inputs_changed(&mut self, output: &Mutex<impl Write>) -> io::Result<()> {
        if let Outcome::Published(doc) = self.stop(output, -32801, "verification inputs changed")? {
            clear(output, &doc)?;
        }
        Ok(())
    }

    pub(super) fn workspace_changed(
        &mut self,
        output: &Mutex<impl Write>,
        method: &str,
        params: &Value,
    ) -> io::Result<()> {
        let Some(job) = &self.0 else { return Ok(()) };
        let obsolete = match method {
            "workspace/didChangeWorkspaceFolders" => params["event"]["removed"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|folder| {
                    folder["uri"]
                        .as_str()
                        .is_some_and(|uri| Snapshot::within(&job.uri, uri))
                }),
            "workspace/didChangeWatchedFiles" => params["changes"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|change| {
                    change["uri"]
                        .as_str()
                        .is_some_and(|uri| job.snapshot.includes(uri))
                }),
            _ => true,
        };
        if obsolete {
            self.inputs_changed(output)?;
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

    fn stop(
        &mut self,
        output: &Mutex<impl Write>,
        code: i32,
        message: &str,
    ) -> io::Result<Outcome> {
        if let Some(job) = self.0.take() {
            job.cancelled.store(true, Ordering::Relaxed);
            job.worker.thread().unpark();
            let outcome = job
                .worker
                .join()
                .map_err(|_| io::Error::other("verification worker failed"))??;
            if matches!(outcome, Outcome::Cancelled) {
                error(output, &job.id, code, message)?;
            }
            return Ok(outcome);
        }
        Ok(Outcome::Cancelled)
    }

    pub(super) fn start(
        &mut self,
        scope: &'s Scope<'s, '_>,
        output: &'s Mutex<impl Write + Send>,
        id: &Value,
        params: &Value,
        documents: &super::documents::Documents,
        encoding: super::Encoding,
    ) -> io::Result<()> {
        let doc = &params["textDocument"];
        let (Some(uri), Some(version)) = (doc["uri"].as_str(), doc["version"].as_i64()) else {
            return error(output, id, -32602, "expected a document URI and version");
        };
        let Some(document) = documents.get(uri) else {
            return error(output, id, -32602, "document is not open");
        };
        if document.version != version {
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
        let snapshot = match Snapshot::capture(uri, documents) {
            Ok(snapshot) => Arc::new(snapshot),
            Err(e) => {
                let diagnostics = json!([{"code":"project-input","message":e.to_string()}]);
                return send(
                    output,
                    json!({"jsonrpc":"2.0","id":id,"result":{
                        "textDocument":doc,"scope":"document","target":"functions",
                        "status":"blocked","protection":"project",
                        "proofMode":params["proofMode"].as_str().unwrap_or("inline"),
                        "diagnostics":diagnostics,"report":{"diagnostics":diagnostics}
                    }}),
                );
            }
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel = cancelled.clone();
        let source = document.text.clone();
        let document_uri = uri.to_owned();
        let request = id.clone();
        let inputs = snapshot.clone();
        let worker = scope.spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(30);
            let (run, stale) = inputs.monitor(&cancel, || {
                verifier
                    .bounded(cancel.clone(), deadline)
                    .prove_functions(&source, inputs.baseline.as_deref())
            });
            if stale {
                error(output, &request, -32801, "verification inputs changed")?;
                return Ok(Outcome::Invalidated);
            }
            if cancel.load(Ordering::Relaxed) {
                return Ok(Outcome::Cancelled);
            }
            let uri = document_uri.as_str();
            let document = json!({"uri":uri,"version":version});
            let diagnostics = feedback::diagnostics(uri, &source, encoding, &run);
            let report = run.report;
            let replay = feedback::replay(uri, &source, report.proof_mode, inputs.baseline.is_some());
            let reply = json!({
                "jsonrpc":"2.0","id":request,
                "result":{
                    "textDocument":document,"scope":"document","target":"functions",
                    "protection":if inputs.baseline.is_some() {"project"} else {"unprotected"},"proofMode":report.proof_mode,
                    "diagnostics":diagnostics,"replay":replay,
                    "status":status(&report,&source),"report":report
                }
            });
            if inputs.changed() {
                error(output, &request, -32801, "verification inputs changed")?;
                return Ok(Outcome::Invalidated);
            }
            if cancel.load(Ordering::Relaxed) {
                return Ok(Outcome::Cancelled);
            }
            send(output, reply)?;
            while !cancel.load(Ordering::Relaxed) {
                std::thread::park_timeout(Duration::from_millis(250));
                if inputs.changed() {
                    clear(output, &document)?;
                    return Ok(Outcome::Invalidated);
                }
            }
            Ok(Outcome::Published(document))
        });
        self.0 = Some(Job {
            id: id.clone(),
            uri: uri.into(),
            snapshot,
            cancelled,
            worker,
        });
        Ok(())
    }
}
