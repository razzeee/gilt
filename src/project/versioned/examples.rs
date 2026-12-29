use super::super::{Options, Output, Result, Selection, checked_program, example_result};
use gilt::{Diagnostic, engine, syntax};
use serde_json::json;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub(in crate::project) struct Counts {
    selected: usize,
    failed: usize,
    filtered: usize,
}

impl Counts {
    pub(in crate::project) fn evaluate(
        &mut self,
        p: &syntax::Program,
        (name, text): (&str, &str),
        candidate: Option<(&str, &str)>,
        opts: &Options,
        out: &mut Output,
    ) {
        let kind = if candidate.is_some() {
            "independent"
        } else {
            "source"
        };
        for t in &p.tests {
            let id = format!("{name}::{}", t.name);
            if opts.get("--filter").is_some_and(|s| !id.contains(s))
                || opts.get("--exact").is_some_and(|s| s != id)
            {
                self.filtered += 1;
                continue;
            }
            self.selected += 1;
            let (result, call) = engine::eval_example(&t.body, p);
            let status = if let Some(d) = example_result(t, result) {
                if let (Some((file, source)), Some(site)) = (candidate, call) {
                    out.diagnostic(file, source, &d, false);
                    out.diagnostic(
                        name,
                        text,
                        &Diagnostic::new(
                            "example-call",
                            format!("call in `{id}` failed"),
                            site.start,
                            site.end,
                        ),
                        false,
                    );
                } else {
                    out.diagnostic(name, text, &d, false);
                }
                self.failed += 1;
                "failed"
            } else {
                "passed"
            };
            out.event(json!({"phase":"test", "id":id, "status":status, "kind":kind}));
        }
    }

    pub(in crate::project) fn evaluate_file(
        &mut self,
        path: &Path,
        text: &str,
        p: &syntax::Program,
        (name, source): (&str, &str),
        opts: &Options,
        out: &mut Output,
    ) -> Result<()> {
        let id = path.to_str().ok_or("expected UTF-8 path")?;
        out.event(json!({"phase":"independent", "id":id, "status":"selected",
            "source":name, "detail":format!("Examples for {name}")}));
        match syntax::parse_examples(text, p) {
            Ok(cases) => self.evaluate(&cases, (id, text), Some((name, source)), opts, out),
            Err(d) => {
                out.diagnostic(id, text, &d, false);
                out.status("test", id, "blocked");
            }
        }
        Ok(())
    }

    pub(in crate::project) fn report(self, kind: &str, out: &mut Output) {
        let Self {
            selected,
            failed,
            filtered,
        } = self;
        out.event(json!({
            "phase":"examples", "id":kind, "status":"counted", "selected":selected,
            "failed":failed, "filtered":filtered,
            "detail":format!("{selected} selected, {failed} failed, {filtered} filtered out")
        }));
    }
}

pub(in crate::project) fn run(
    selection: &Selection,
    examples: Option<&BTreeMap<String, PathBuf>>,
    opts: &Options,
    out: &mut Output,
) -> Result<()> {
    let mut source = Counts::default();
    let mut independent = Counts::default();
    if let Some(paths) = examples {
        selection.require_sources(paths.keys(), out);
    }
    for file in selection.files {
        let name = selection.name(file)?;
        let Some(text) = out.read_source(file, name)? else {
            out.status("test", name, "blocked");
            continue;
        };
        let p = match checked_program(&text, "test") {
            Ok(p) => p,
            Err(d) => {
                out.diagnostic(name, &text, &d, false);
                out.status("types", name, "failed");
                out.status("test", name, "blocked");
                continue;
            }
        };
        out.status("types", name, "passed");
        source.evaluate(&p, (name, &text), None, opts, out);
        if let Some(path) = examples.and_then(|m| m.get(name)) {
            let input = selection.example(file, path, opts.has("--examples"))?;
            let Some(examples) =
                out.read_source(&input, path.to_str().ok_or("expected UTF-8 path")?)?
            else {
                continue;
            };
            independent.evaluate_file(path, &examples, &p, (name, &text), opts, out)?;
        }
    }
    if source.selected + independent.selected == 0 && (opts.has("--filter") || opts.has("--exact"))
    {
        out.status("test", "no matching examples", "failed");
    }
    source.report("source", out);
    independent.report("independent", out);
    Ok(())
}
