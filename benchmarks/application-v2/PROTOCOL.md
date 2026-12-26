# Application calibration v2 protocol

Status: fixed before solver trials. This is assistant-authored calibration over
externally grounded requirements, **not** the independent 30-task effectiveness
study. Keep outcomes separate from all earlier pilots.

## Four changes

1. **Reservation accounting repair:** two faulty bodies misidentify outgoing
   reservation participants and omit incoming reservation capacity. Restore the
   complete reservation-aware admission behavior.
2. **Resolution/rollback repair:** two faulty bodies fail to mark a reservation
   resolved and leak tentative state from a failed chain. Restore terminal-status,
   account and immutable-history consistency across composed operations.
3. **Reverse reservation fold:** change the correct active-history scan to a
   decreasing index while preserving all outcomes and arithmetic guarantees.
4. **Iterative chain processing:** replace recursive `process_from` with a loop,
   preserving ordered independent chains, exact error attribution, open-chain
   policy, accounts, history and status metadata. Calls back through `process` or
   `process_from` do not satisfy the refactor.

Use the implemented subset in `SEMANTICS.md` and `PENDING.md`, including their
explicit upstream deviations. Rust and Verus receive equivalent requirements,
identical public cases and exact inventories of their available functions and
contracts. Full starting sources are visible; corrected bodies for repairs and
alternative refactor reference bodies are not. Only named executable bodies are
editable; signatures, contracts, proof helpers, driver and dependencies are fixed.

## Arms, schedule and limits

- Rust + public native tests versus Verus + whole-program proof/public tests.
- proof-lang is unsupported for all four application changes. Retain 0/4 coverage
  and all eight unsupported repetition cells; do not substitute Rust adapters.
- Two repetitions per task/arm: **16 supported trials**, eight unsupported cells.
- Model `openai/gpt-6-astra#medium`; fresh tool-denied one-step sessions. Rotate
  arm order by `(repetition + task_index) % 2`.
- Maximum five model requests, 120 seconds per request, ten minutes per trial.
  No result-dependent additions/replacements. Infrastructure failures stay visible.
- Parse errors count as attempts. Preserve response/session metadata and raw token
  components. Unknown usage is null, with known lower-bound counts separately.
- Compiler/runtime limits and isolation probes use the existing sandbox. A
  transport smoke probe must produce exactly one measured assistant response
  before solver trials begin; its usage is reported separately.

## Preflight and grading

Before trials, verify both native references and all task references, reject both
compound repair seeds, and verify composed reverse-fold/iterative-chain chunks in
both application orders. Reject stale, conflicting or tampered chunk metadata.
Freeze input files, corpus, public cases, source hashes and schedule in the output
directory. A controller lock prevents two surviving/resumed runners from issuing
duplicate requests. Resume preserves completed trials and conservatively records
incomplete trials as interrupted instead of silently retrying them.

Final grading compares all accounts, immutable request history, resolution status,
derived outgoing/incoming reservations and per-event result codes against the
common Python mathematical-integer oracle. All final candidates receive the same
hidden corpus. Source proofs are recorded separately from these finite observations.
Both refactors also require changed source and structural evidence of the requested
iteration direction or absence of recursive dispatch. Audit retained source before
claiming refactor completion; regex matching alone is not a proof of structure.

Report success and consumption on matched trials, retain failed/unsupported trials
in their denominators, and do not treat repetitions as independent tasks. Where
both arms succeed first-proposal, prompt-size differences do not establish a
feedback-mediated productivity effect. The 30-task decision thresholds are not
redefined for this small calibration.

## Effort and trust boundaries

The application, specifications and oracle were built during the current agent
session. Setup effort was not measured prospectively as a controlled human study;
report that limitation rather than treating prebuilt fixtures as free. Primary
source selection, adaptation, references and hidden grading still share the
assistant/model family with solvers. Source correctness assumes the verifier,
solver, compiler and host boundary described in the semantic documents. No durable
I/O, concurrency or independently checked certificate claim is made.
