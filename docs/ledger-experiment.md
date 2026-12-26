# Verus ledger application-kernel experiment

## Observed outcome

The frozen run completed 15 of 16 trials: Rust 8/8 and Verus 7/8, all
passing on their first proposal. Each final candidate matched 1,648 hidden state
snapshots. The remaining Verus reverse-refactor trial was transport-blocked.
Its existing session contained an interrupted response followed by an automatic
retry; supplementary grading of that recovered response passed both verification
and all hidden snapshots. The original trial status is preserved.

On the **seven fully measured matched pairs**, Rust used 12,076 input, 848 output
and 84 reasoning tokens; Verus used 18,687 input, 1,241 output and 122 reasoning
tokens. Cache counts were zero. Verus used **54.7% more input tokens** with no
observed repair-success advantage. These are token measurements, not billing.
The recovered response reports another 343 input, 256 output, 76 reasoning and
2,176 cache-read tokens, but its interrupted predecessor has no usage measurement;
full-run consumption is therefore unknown. A blocked-trial zero in the original
summary means missing measurement, not zero consumption.

The recovered artifact is retained separately under
`evidence/ledger-v1/recovered-verus-reverse/`; `audit.json` reconstructs its prompt,
source, proof result and native outputs alongside the original 15 trials.
All four final reverse implementations use a decreasing index. Reference,
reverse-reference and composed-chunk checks passed in both arms; all three seeded
bugs were rejected in each arm.

**Conclusion:** Verus supports these multi-function guarantees without a new
language. This small, assistant-authored experiment still has a first-proposal
ceiling effect and establishes no agent-productivity advantage. Retain Verus as
the application-verification foundation; harder independently authored changes
are needed before the planned effectiveness study.

This advances the six isolated-task calibration to a shared, native, in-memory
ledger kernel. It remains an application slice, not a production database or a
durable financial system. The protocol was fixed before model trials in
`benchmarks/ledger/PROTOCOL.md`.

## Verified transition and boundaries

`examples/verus/ledger.rs` contains the ledger state, mathematical batch-sum
specification, a proved monotonicity lemma, checked batch admission, the ledger
transition and a stale-retry wrapper. Its reference verified with **6 verified,
0 errors** using the pinned Verus release. `ledger_rust.rs` implements the same
executable policy without claiming formal verification.

- Accepted batches debit the sender by the full batch sum plus one fee, credit
  the recipient by the batch sum, and credit the treasury by the fee.
- The mathematical sum of all three balances is preserved.
- Authorization, revocation, frozen state, sender funds and recipient/treasury
  capacity all gate acceptance.
- Rejection preserves every state field. Accepted sequence numbers increase;
  duplicate and older sequence numbers cannot reapply a transfer.
- An empty batch can still charge its fee and consume its sequence number.
- Batch loops have checked bounds/arithmetic and a decreasing termination measure.

The specifications and proof helpers are host-owned. Model proposals replace one
named body only, with proof escape hatches excluded from the proposal surface.
Every Verus proposal verifies the whole program; saved success flags are never
trusted as substitutes for verification. Two disjoint refactor chunks are also
composed and reverified; stale, tampered and conflicting body chunks are rejected.

Authorization booleans are trusted caller decisions. The CLI is a single-threaded
trace driver. Atomicity means returned state is wholly old or wholly new; this is
not filesystem atomicity or a concurrency theorem. Rust compilation, OS execution,
the verifier/toolchain and the adequacy of the specifications remain trust
boundaries. This does not close independent-certificate or durable-I/O proof work.

## Evaluation

### Measurement hardening after v1

Future runs persist `attempt-N.transport.json` before sending each proposal.
The record contains the session ID, known token components, completeness status
and sanitized assistant-message metadata. It excludes reasoning text and provider
response bodies. A transport failure still rejects the trial; automatic retries
are not silently accepted as a one-response trial. Cleanup errors are recorded
without replacing the original exception.

For infrastructure-blocked trials and affected aggregate totals, `usage` is now
`null`, `usage_complete` is false and `known_usage` reports only captured counts.
This is conservative even if a failure occurred after some completed requests.
Session IDs allow subsequent investigation without issuing another model request;
an unresponsive server can still prevent collecting usage, and forced process
termination can leave only the initial session record.

The original v1 sources and outcomes remain frozen. Its original transport is
archived as `evidence/ledger-v1/model_transport-original.py`; the runner with its
restart-recovery changes is archived as `runner-with-resume.py`. The updated audit
checks the original transport against the frozen manifest hash.
`audit-transport-accounting-v2.json` audits those same trials with explicit unknown
consumption; it is not a new model experiment and does not replace `audit.json`.

### Results

Rust completed 8/8 trials and Verus 7/8 through the strict transport. All 15
completed trials passed on their first proposal, matching all 1,648 hidden
snapshots. Reference reverse traversals and composed chunks passed; all six
seeded-defect cells were rejected.

The final Verus session encountered a WebSocket failure and automatic retry.
Its recovered response separately passed verification and all hidden snapshots.
The original record remains infrastructure-blocked; supplementary evidence is in
`evidence/ledger-v1/recovered-verus-reverse/`. Interrupted-response usage is
unknown, not zero. Recovery issued no new model request.

Across the seven matched uninterrupted trials per arm, Rust used 12,076 input
tokens and Verus 18,687 (**54.7% more**). Output/reasoning counts were 848/84
for Rust and 1,241/122 for Verus; cache counts were zero. These are token
components, not billing estimates. The recovered trial is excluded.

Verus preserved useful state-transition guarantees, but this calibration showed
no agent-productivity advantage. First-proposal success still dominates; harder,
independently authored changes and measured specification effort remain needed.

Four changes: fix ignored revocation, fix cumulative batch budgeting, fix double
fee credit, and reverse the batch traversal without changing behavior. Compare
Rust example feedback against Verus proof/example feedback, with two repetitions
per change/arm. This schedules 16 trials, at most five proposals each, using the
same measured model, isolated execution and host-owned grading as calibration.

The hidden oracle uses Python mathematical integers and 106 deterministic traces
covering **1,648 post-request snapshots per final candidate**. These include
sequential updates, denied requests, retries, aggregate overflow, capacity limits,
empty batches and sequence boundaries. Common hidden behavioral checks do not
give the Rust-only arm a universal proof. Refactors additionally need inspection
of actual reverse traversal; unchanged code is not a completed refactor.

References, seeded-defect rejections, model transcripts, usage, compiled execution
logs and exact hidden traces live in `evidence/ledger-v1/`. The experiment runner is
`scripts/ledger_experiment.py`; `scripts/audit_ledger.py` reconstructs usage and
traces, checks source hashes, and identifies reverse-index structures for review.

The task designer and solver use the same model family. This is still calibration,
not the independently authored 30-task effectiveness evaluation. No general
productivity claim follows from success on these four changes.
