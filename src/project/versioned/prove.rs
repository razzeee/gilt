use super::Output;
use gilt::{symbolic::Verifier, syntax::Program};
use serde_json::json;

pub(in crate::project) fn prove(
    name: &str,
    source: &str,
    program: &Program,
    verifier: &mut Verifier,
    out: &mut Output,
) {
    let report = verifier.prove_functions(source, None).report;
    let incomplete =
        report.functions.len() != program.functions.len() || crate::project::incomplete(&report);
    for function in &program.functions {
        let id = format!("{name}::{}", function.name);
        let Some(f) = report
            .functions
            .iter()
            .find(|item| item.name == function.name)
        else {
            out.status("function", &id, "blocked");
            continue;
        };
        let status = if f.status == "inconclusive" {
            "incomplete"
        } else {
            f.status
        };
        let contract = &source[function.span.start..function.header_end];
        let detail = format!(
            "{contract}\nAdmitted input: {}. Safety or contract violation: {}.",
            f.non_vacuity, f.counterexample_query
        );
        out.event(json!({
            "phase":"function", "id":id, "status":status,
            "contract":contract, "non_vacuity":f.non_vacuity,
            "counterexample_query":f.counterexample_query,
            "counterexample_replayed":f.counterexample_replayed, "detail":detail
        }));
    }
    for d in &report.diagnostics {
        out.diagnostic(name, source, d, false);
    }
    if incomplete {
        out.exit = 3;
        out.status("proof", name, "incomplete");
    } else {
        out.status("proof", name, report.status);
    }
}
