use crate::project::{Output, checked_program};
use gilt::{
    Diagnostic, baseline,
    symbolic::{self, quality::comparison},
    syntax::Program,
};
use serde_json::json;

pub(in crate::project) fn check(
    name: &str,
    old: &str,
    source: &str,
    program: &Program,
    snapshot: &str,
    out: &mut Output,
) -> Result<(), Diagnostic> {
    let review = |reason: String| Diagnostic::new("review-required", reason, 0, 0);
    let trusted = checked_program(old, "verify")
        .and_then(|p| {
            baseline::compare(&p, snapshot)?;
            baseline::pinned_snapshot(&p)
        })
        .map_err(|d| review(format!("trusted revision: {}", d.message)))?;
    let candidate = baseline::pinned_snapshot(program)?;
    if !trusted.functions.keys().eq(candidate.functions.keys()) {
        return Err(review("protected function set changed".into()));
    }
    let before = trusted.definitions.as_ref().unwrap();
    let after = candidate.definitions.as_ref().unwrap();
    for dependency in before.keys().chain(after.keys()) {
        if before.get(dependency) != after.get(dependency)
            || trusted.functions[dependency] != candidate.functions[dependency]
        {
            return Err(review(format!(
                "protected dependency `{dependency}` changed"
            )));
        }
    }
    for (function, contract) in &trusted.functions {
        let revised = &candidate.functions[function];
        if revised == contract {
            continue;
        }
        if let Some(mut error) = contract.layout_change(revised, program, function) {
            error.code = "review-required".into();
            return Err(error);
        }
        if revised.parameters != contract.parameters
            || revised.returns != contract.returns
            || revised.decreases != contract.decreases
        {
            return Err(review(format!(
                "signature or decreases clause changed for `{function}`"
            )));
        }
        let outcome = comparison::compare(old, source, function, &symbolic::solver_path());
        let evidence = json!(outcome);
        out.event(json!({
            "phase":"comparison", "id":format!("{name}::{function}"),
            "status":evidence["status"], "comparison":evidence, "detail":evidence.to_string()
        }));
        if !outcome.preserves() {
            if matches!(outcome, comparison::Comparison::Incomplete { .. }) {
                out.exit = 3;
            }
            return Err(review(format!(
                "could not establish compatibility for `{function}`"
            )));
        }
    }
    Ok(())
}
