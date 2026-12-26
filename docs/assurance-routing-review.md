# Stateful routing pilot: audit notes

Status: final audit passed with `complete: true`; see
`docs/assurance-routing-results.md` for the full comparison and decision.

## What the treatment does

The prototype removes noneditable function bodies from the prompt. It keeps
contracts, specification definitions and editable bodies, and never changes the
full source supplied to Rust/Verus. Both language arms receive the same context
treatment and public traces. This measures interface-context packaging rather
than proof synthesis or a new language's execution characteristics.

The corpus split contains 33 public traces (252 snapshots) and 104 hidden traces
(1,040 snapshots), with no exactly duplicated traces across the split. These are
reused assistant-authored traces, not independently constructed application tests.

## Inspected repair mechanism

First-repetition iterative-chains trials in both Verus conditions required a
second proposal. Their initial feedback reported failed conservation and final
state postconditions at an early return from the loop. The accepted versions
explicitly carry the ghost snapshot's equality to `model(s)` as a loop invariant
(`original == model(s)` or `initial == model(s)`).

Both inspected final bodies iterate through chain boundaries, update the cursor
to the next boundary, append result codes, and handle a trailing linked event as
a failure. Neither delegates the requested iteration back to process_from.
The full verifier accepted these bodies with the unchanged postconditions.

This is proof bookkeeping repair, not evidence that verification caught an
executable behavioral defect that Rust tests missed. Hiding other implementation
bodies did not remove this obligation. Any future automation of snapshot/frame
invariants must still discharge them in Verus rather than assume them. That is a
candidate follow-up mechanism, not a change to the current frozen treatment.

## Audit safeguards

The auditor reconstructs prompts from frozen context policy, checks retained
source against protected-body proposals, reconstructs native snapshot grades,
checks verifier success, and reconciles session IDs and component usage.
`--partial` is explicitly labeled and cannot produce complete-schedule gates.
Adversarial tests reject changed public corpora, duplicate preflight cells,
tampered prompts/usage and disabled Python assertions. Tests use disposable
copies of retained evidence; measured artifacts are not modified.

Authoring effort for the context prototype was not metered. The setup artifact
reports preflight time and marks historical effort unknown. Consequently this
pilot cannot establish amortized total-cost parity, even if its marginal model
usage gate passes. Cold contract authoring and specification maintenance remain
separate work in the overall assurance-at-parity design.
