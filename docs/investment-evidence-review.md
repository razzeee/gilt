# Investment evidence review

**Recommendation:** prioritize a bounded Verus-based agent-workflow experiment;
pause broad new-language expansion. Existing evidence supports useful verified
kernels, but establishes neither proof-driven productivity nor a reason to build
a new language. This is a same-system artifact review, not independent benchmark
authorship or an independent replication. No model trials were run for this note.

## What the records actually establish

- `evidence/application-calibration-v1/audit.json`, cross-checked against all 16
  retained `trial-*/trial.json` files, records 8/8 hidden successes per supported
  arm, with 1,288 snapshots per candidate. Rust needed eight proposals; Verus ten.
  Raw input/output components are respectively 47,152/2,585 and 134,619/6,749;
  median controller times are 10.14 and 26.70 seconds. These are observed costs,
  not billing estimates or statistically established population effects.
  gilt supports **0/4** tasks, with eight unsupported cells retained.
- `evidence/application-calibration-v1/preflight.json` records both compound seeds
  rejected, references accepted, and composed refactors accepted in either order,
  with invalid chunks rejected. This establishes a working integration gate,
  not measured productivity for agents independently composing changes: the
  preflight composition uses prepared chunks (`chunks-verus.json`).
- The two extra Verus proposals were both iterative-chain refactors. For example,
  `trial-0-iterative-chains-verus/attempt-0/build.json` reports failed total/state
  postconditions; `attempt-1.response.json` supplies additional proof assertions
  and `trial.json` records acceptance. That is concrete proof-feedback activity,
  but not evidence that proof discovered a behavioral bug missed by tests.
  The audit explicitly leaves structural source inspection necessary; its
  `structural: true` flag alone is insufficient to certify every refactor.
- Earlier evidence does not reverse this picture. In
  `evidence/calibration-v1/audit.json`, the common four-task subset has eight
  successes each, with gilt/Rust/Verus using 10/8/10 proposals and
  13,666/10,322/14,924 input tokens. `evidence/ledger-v1/summary.json` has Rust
  8/8 and Verus 7/8 scheduled successes; the missing Verus reverse-fold trial is
  infrastructure-blocked (`expected exactly one assistant message`), not a
  demonstrated solver failure. Keep it visible rather than silently dropping it.
  Both `evidence/agent-trials-measured/summary.json` and
  `evidence/agent-trials-compact/summary.json` show first-proposal success in all
  six trials per feedback condition: changing prompt verbosity changes costs
  without demonstrating feedback-mediated repair gains.

## Confounding and assurance value

The application protocol (`benchmarks/application-v2/PROTOCOL.md`) fixes contracts,
proof helpers and dependencies and exposes complete starting sources. This tests
body repair inside a substantial prepared scaffold, not specification discovery,
architecture, or application development from requirements. Setup was not measured
prospectively. Authors, oracle construction and solvers share the assistant/model
family. Hidden-to-solver data is not independent authorship; four related tasks
with two repetitions are not sixteen independent task samples. Full-source proof
scaffolding and extra proof obligations also confound a simple token comparison.
The archived support-file omission in
`evidence/application-calibration-v1/audit-support.json` is disclosed after launch;
its stated provenance match is useful, but does not make the original freeze
complete retroactively.

There is real assurance beyond tests: `examples/verus/pending.rs` specifies
reservation capacity, unique request identities, status consistency and exact
decision semantics over sequence models; `examples/verus/chains.rs` supplies
composed chain semantics. Accepted source proofs constrain all inputs satisfying
the contracts, subject to verifier/toolchain trust. Finite hidden snapshots do
not establish those universal properties, and proofs do not establish that the
chosen specification matches all real requirements.

Durability is a separate boundary. In `scripts/application_store.py`, recovery
validates records and replays the native kernel; publication uses file fsync,
rename and directory fsync; submissions enforce batch-identity retry consistency.
These are useful engineering mechanisms. They remain trusted Python/filesystem
logic, with whole-history replay on submissions and recovery. The passing Rust
and Verus results in `evidence/application-store-v2/summary.json` are integration
test evidence, not a crash-consistency theorem, scalable-storage result, or
gilt application coverage.

## Decision gates and smallest decisive follow-up

1. **Keep the existing effectiveness gate.**
   `benchmarks/comparative-evaluation-protocol.md` requires a frozen 30-task,
   three-repetition study, ≥90% support and hidden success, no accepted seeded
   violations, ≥20% validated consumption reduction with paired task-group 95%
   uncertainty excluding zero, ≤10% median latency regression, ≥95% usage
   coverage, and explicit amortized setup effort. No calibration here discharges
   that gate; unsupported application tasks already block a broad gilt claim.
2. **Separate assurance investment from productivity investment.** Fund Verus
   integration where the specified invariants justify its observed overhead.
   Require an identified capability or measured ergonomic obstacle that a thin
   Verus workflow cannot address before funding language/runtime expansion.
   Independent certificates and native assurance remain separate milestones.
3. **Smallest next experiment:** freeze one externally selected, nontrivial change
   to the existing reservation/chain application that needs a new contract and
   crosses the durable retry boundary. Have a reviewer outside this authoring
   system fix requirements, hidden adversarial cases and acceptance criteria.
   Compare Rust+tests with Verus+tests, count specification/setup and failed
   attempts, and separately report kernel proof and host-boundary outcomes.
   Use a predeclared small repetition budget; retain unsupported gilt as
   such. Stop expansion if specifications or host assumptions cannot be made
   credible, or if Verus meets the need without a language-specific obstacle.
   A favorable result licenses the larger study, not a productivity claim.

This follow-up is decisive for the **next investment tranche**, not sufficient to
choose a language foundation statistically. Repeating easy repairs with shorter
prompts would mostly measure packaging again.
