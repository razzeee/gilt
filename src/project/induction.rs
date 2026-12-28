use super::{Output, json, symbolic};

pub(super) fn check(file: &str, source: &str, out: &mut Output) {
    let proof = symbolic::induction::prove(source);
    let detail = format!(
        "initial: {}; step: {}. Z3 checks every initial state and every admitted event in each invariant state (state: {}, event: {}). Skips histories, examples, fairness and completion.",
        proof.initial,
        proof.step,
        proof.state_type.as_deref().unwrap_or("unknown"),
        proof.event_type.as_deref().unwrap_or("unknown")
    );
    out.event(json!({
        "phase":"symbolic-induction", "id":file, "scope":"file", "status":proof.status,
        "state_type":proof.state_type, "event_type":proof.event_type,
        "initial":proof.initial, "step":proof.step, "detail":detail
    }));
    if let Some(d) = proof.diagnostic {
        out.diagnostic(file, source, &d, false);
    }
}
