use crate::project::{Output, checked_program};
use gilt::{
    Diagnostic, baseline,
    symbolic::{self, quality::comparison},
    syntax::Program,
};
use serde_json::json;

pub(in crate::project) fn check(
    name: &str,
    revision: (&str, &str),
    compatible: bool,
    source: &str,
    program: &Program,
    snapshot: &str,
    out: &mut Output,
) -> Result<(), Diagnostic> {
    let (tree, old) = revision;
    let trusted = checked_program(old, "verify")
        .and_then(|p| {
            baseline::compare(&p, snapshot)?;
            baseline::protected_snapshot(&p)
        })
        .map_err(|d| {
            out.diagnostic(&format!("{tree}:{name}"), old, &d, false);
            Diagnostic::new(
                "review-required",
                format!("trusted revision: {}", d.message),
                0,
                0,
            )
        })?;
    if !compatible {
        baseline::compare(program, snapshot)?;
    }
    let candidate = baseline::protected_snapshot(program)?;
    let review = |function: &str, reason: String| {
        let span = program
            .functions
            .iter()
            .find(|f| f.name == function)
            .map(|f| match trusted.functions.get(function) {
                Some(contract) if candidate.functions.get(function) != Some(contract) => {
                    contract.change_span(f)
                }
                Some(_) => f.body.start..f.body.end,
                None => f.name_start..f.header_end,
            })
            .unwrap_or_default();
        Diagnostic::new("review-required", reason, span.start, span.end)
    };
    if !trusted.functions.keys().eq(candidate.functions.keys()) {
        let added = candidate
            .functions
            .keys()
            .find(|key| !trusted.functions.contains_key(*key));
        return Err(review(
            added.map_or("", String::as_str),
            "protected function set changed".into(),
        ));
    }
    if let Some(mut error) = trusted.layout_change(&candidate, program) {
        error.code = "review-required".into();
        return Err(error);
    }
    let before = trusted.definitions.as_ref().unwrap();
    let after = candidate.definitions.as_ref().unwrap();
    for dependency in before.keys().chain(after.keys()) {
        if before.get(dependency) != after.get(dependency)
            || !trusted.same_bindings(&candidate, dependency)
            || trusted.functions[dependency] != candidate.functions[dependency]
        {
            return Err(review(
                dependency,
                format!("protected dependency `{dependency}` changed"),
            ));
        }
    }
    for (function, contract) in &trusted.functions {
        let revised = &candidate.functions[function];
        if revised == contract {
            if !trusted.same_bindings(&candidate, function) {
                return Err(review(
                    function,
                    format!("resolved calls or types changed for `{function}`"),
                ));
            }
            continue;
        }
        if revised.parameters != contract.parameters
            || revised.returns != contract.returns
            || revised.decreases != contract.decreases
        {
            return Err(review(
                function,
                format!("signature or decreases clause changed for `{function}`"),
            ));
        }
        let outcome = comparison::compare(old, source, function, &symbolic::solver_path());
        let mut evidence = json!(outcome);
        for key in ["inputs", "result"] {
            if let Some(value) = evidence.get_mut(key) {
                crate::project::decimal_witness(value);
            }
        }
        out.event(json!({
            "phase":"comparison", "id":format!("{name}::{function}"),
            "status":evidence["status"], "comparison":evidence, "detail":evidence.to_string()
        }));
        if !outcome.preserves() {
            if matches!(outcome, comparison::Comparison::Incomplete { .. }) {
                out.exit = 3;
            }
            return Err(review(
                function,
                format!("could not establish compatibility for `{function}`"),
            ));
        }
    }
    Ok(())
}
