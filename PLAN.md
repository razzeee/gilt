# Historical plan: prove a change-safe transfer policy

This document records the original experiments. The team completed the
[transfer demonstration](docs/proof-results.md). Later sections record work
that earlier sections still describe as open. For current capabilities, see
the [README](README.md). The [roadmap](ROADMAP.md) tracks remaining work.

## Open research objective

Latest agent-value evidence: `docs/browser-agent-value-followup-results.md`.
The first browser pilot failed its output-premium gate (37.8%). Checked scalar
bindings removed the observed expression-repetition restriction; four existing TS
agent bodies then verified unchanged. One prospective follow-up on four new tasks
passed all retained gates: 8/8 successes per arm, verified input +8.34%, output
+2.28%, and median time +0.17%. All 16 finals were rechecked and usage is complete.
This supports bounded incremental source-assurance value, not total-cost parity,
independent task effectiveness or an end-to-end application claim. The planned
comparison is finished; owner-selected browser integration is the next evidence gap.

The browser follow-up now includes verified immutable-record transitions; see
`docs/browser-state-transitions.md`. Start/cancel/finish lifecycle updates come
from the generated module. Four composed freshness/cancellation properties also
prove over full-width inputs. All 64 Rust tests (including solver/native/Node)
and Clippy pass; the generated browser race/cancel demo passes. Evidence and source
snapshots are in `evidence/browser-state-v1/`. This is a bounded demo integration,
not a production deployment or a general TypeScript-equivalence claim.

Initial browser implementation: `docs/browser-policy-slice.md`. The browser
route is now an executable, bounded slice: TypeScript-shaped scalar functions,
protected full-program proof gate, exact BigInt JavaScript emission and a search
adapter that calls the compiled policy. All 60 Rust tests pass with solver/native
checks enabled; Node arrival-order checks and browser race/cancel interactions pass.
This does not prove the whole async adapter or establish application-scale costs.
Records/reducers were absent in that first slice; `.vts` tooling remains missing. Prior benchmark results below
are historical and do not veto this browser investigation.

The final discovery benchmark is complete under `benchmarks/broad-proof-v1.md`:
truncate/pop, nested prefix maxima, and coupled append/revision updates, each
with supplied versus authored contracts. All 12 reference/seed/weak/false-contract
preflight checks passed. All 12 trials succeeded and the artifact audit passed.
`docs/broad-proof-results.md` closes the benchmark phase and recommends a concrete
Rust/Verus workflow slice rather than further toy trials or broad language expansion.
This explicitly measures contract-writing attempts while keeping a protected
intended guarantee, rather than allowing authored contracts to weaken acceptance.

Fresh model collection is complete and audited under
`benchmarks/proof-failure-collection-v1.md`: six trials on three related,
previously untrialed record/vector tasks. It retains successes and all failure
types and allows one checked snapshot-assistance attempt per failed proposal.
All six proposals passed immediately; assistance was never invoked. See
`docs/proof-failure-collection-results.md`. This is mechanism discovery, not a
paired productivity comparison; general repair effectiveness remains unmeasured.

Latest engineering screen: `docs/frame-assist-screen.md`. A checked snapshot-fact
proposer repairs four known Verus failures and rejects a false invariant, but
helps none of three new references because they already verify. No new measured
model trials launched; broader generalization and setup-cost evidence are still
required before an assurance-at-parity claim.

Current direction after user feedback: `docs/assurance-at-parity.md` evaluates
stronger assurance at comparable cost and a compact Rust/Verus route. The completed
scalar screen's gates remain unchanged; its failure does not settle this new
question. Browser work is a subsequent option. The stateful context-ablation pilot
is frozen in `benchmarks/assurance-routing-v1/PROTOCOL.md`; preflight passed and
16 fresh-session trials are complete and audited in `evidence/assurance-routing-v1/`.
It compares full/interface context in both Rust and Verus, preserving full-program
verification. This first pilot tests context packaging, not proof synthesis or
new-contract authoring. `docs/assurance-routing-results.md` reports all successes
but failed cost/latency gates; the next proposed mechanism is checked proof
assistance on new tasks, not more context trimming alone.

Active follow-up: `benchmarks/compact-proof-v1/PROTOCOL.md` tests the specific
compact-proof hypothesis with four matched full-width scalar tasks, credible
generated test feedback for Rust, and two unsupported application anchors.
All 24 reference/seed preflight cells pass; the fixed 24-trial measured schedule
is complete and audited. The frozen input-saving gates failed; see
`docs/compact-proof-results.md`. The conditional browser direction and
explicit guarantee/speed/interop requirements are in
`docs/browser-pivot-candidate.md`; no browser language implementation is claimed.

Investment recommendation: keep broad expansion conditional; compare assurance
at similar agent cost and investigate compact Rust/Verus authoring. Existing
pilots do not demonstrate general productivity gains. See
`docs/investment-decision.md` for measured costs, the durable scaling probe, and
the external task/reviewer prerequisite. The original effectiveness thresholds
remain unchanged.

The original ambition is **not achieved**: a feature-complete, fast language with
demonstrated agent productivity and broad machine-checked guarantees remains an
open research objective. Completed bounded engineering gates below do not close
that objective. The original three-task pilot had a ceiling effect and showed no
productivity advantage. Next: measurable token accounting, representative matched
tasks and Rust/Verus-or-Creusot comparisons using the preregistered criteria in
`benchmarks/comparative-evaluation-protocol.md`. Unsupported application tasks must
remain visible in coverage results, not be redefined into smaller successes.

## Deliverable and acceptance gate

Current application follow-up: verified retry identities/history, atomic linked
chains, and pending post/void resolution are implemented. The integrated pending
chain program verifies 38 functions with 0 errors; Rust and Verus match 1,288
complete native snapshots, and six pending/rollback mutations reject in each arm.
See `docs/application-kernel.md` for earlier layer evidence and exact boundaries.
Composed reverse-fold and iterative-chain changes also verify. A fixed 16-trial
harder calibration completed under `evidence/application-calibration-v1/`; audited
results are 8/8 successes in each arm, with eight Rust and ten Verus proposals.
See `docs/application-calibration-results.md`. No productivity or
production-completeness claim follows.

Final session accounting is in `docs/application-session-audit.md`: engineering
milestones and calibration are audited, but the requested sustained four-hour
session was not achieved before its original duration window expired. Overnight
elapsed time is not productive work. The resumed audit passes 41 Python tests.

Follow-up durable integration: `scripts/application_store.py` now persists whole
pending/chain batches with exact batch receipts, process locking, atomic journal
publication and full native replay validation. Both Rust and Verus-built engines
are exercised across crashes, retries, terminal-status rollback and concurrent
writers. See `docs/durable-application.md`; filesystem durability remains assumed
and tested rather than an end-to-end Verus theorem.

The first source-grounded multi-account baseline is implemented in
`examples/verus/accounts.rs` with a matched Rust reference. It proves `u128`
arithmetic safety, ledger/endpoint checks, preservation of unrelated accounts,
rejection identity and conservation under a uniform no-overdraft invariant.
Evidence in `evidence/accounts-kernel-v1/` records 4 verified/0 errors, 952 native
traces (3,805 snapshots) matching both references, and three defects rejected in
each arm. The 25 Python checks pass. See `benchmarks/application-v2/kernel-scope.md`
for explicit local semantics. Transfer identities/history, linked chains and
pending transfers remain unimplemented in this baseline; no new solver trials
or productivity claim result from these reference checks.

Externally authored application requirements have now been researched at a pinned
TigerBeetle revision; see `docs/application-task-sources.md`. Candidate briefs and
implementation boundaries are in `benchmarks/application-v2/README.md`. Source
research distinguishes ordinary ID replay, linked-chain rollback and immutable
reservation resolution from local historical-receipt extensions. Selection and
adaptation are still assistant-authored. The local semantic subset, references
and frozen pilot trials are now implemented above; independent task review for
the broader effectiveness study remains pending.

Post-ledger measurement hardening is implemented: session IDs are persisted before
requests, transport failures retain sanitized usage evidence, cleanup failures
cannot mask the original error, and incomplete ledger consumption is explicitly
null with separate known counts. The frozen v1 audit still passes using archived
original sources; `audit-transport-accounting-v2.json` makes its unknown usage
explicit. Regression checks cover automatic retries, missing/invalid usage,
request timeouts, cleanup failure and trial/aggregate accounting. Harder
independently authored tasks remain the next effectiveness-study prerequisite.

The ledger application-kernel follow-up is complete; see
`docs/ledger-experiment.md` and `evidence/ledger-v1/audit.json`. Fifteen trials
completed successfully on their first proposal. One transport-blocked Verus
response was recovered and separately verified; its full usage is unknown.
Seven matched uninterrupted pairs used 12,076 Rust versus 18,687 Verus input
tokens. Transition proofs and composed body chunks passed, but no productivity
advantage was demonstrated. The broader research objective remains open.

Six-task calibration is now recorded in `docs/calibration.md`: 32 actual supported
trials all passed, but gilt covered only four of six tasks. On the four
common tasks, Rust used eight proposals; gilt and Verus used ten each.
Most extra attempts were API/proof-expression friction. No new-language
productivity win is established. Prefer Verus for the next application experiment,
retain unsupported tasks in coverage, and improve task difficulty/API documentation
before freezing the larger study. This is a research direction, not production
completion or a demonstrated general Verus advantage.

Follow-up measurement: session-based token reporting now works. Full proof
reports used 42.4% more input tokens than examples on the pilot; compact proof
feedback reduced its own input use by 24.7%, leaving an 8.4% overhead versus compact
examples. All 24 new measured trials passed on the first proposal. This improves
feedback efficiency but does not demonstrate the original productivity claim.
Protocols, results and audit commands are linked from `docs/agent-trials.md`.

Build and execute a reproducible proof demonstration, not just a language sketch.
For arbitrary 64-bit unsigned sender balances, recipient balances, and amounts,
and either authorization state, prove that a pure transfer policy:

1. Cannot overflow or underflow.
2. Preserves the mathematical sum of the two balances.
3. Leaves both balances unchanged when authorization is absent.
4. Leaves both balances unchanged when funds or recipient capacity are insufficient.
5. Transfers exactly the requested amount when all conditions hold.

Accept a semantics-preserving implementation refactor. Reject an authorization
bypass, an arithmetic error, and an attempt to replace the guarantees with `true`.
Produce inspectable solver inputs and a source-bound results report. Run the demo
and regression tests before reporting completion.

This models a pure balance transition. Authentication, durable transactions,
concurrent updates, retries, and crash recovery are outside this first theorem.

## Execution sequence

### 1. Specify semantics and the trust boundary

- Add checked `u64` execution and arbitrary-precision contract integers.
- Define literal typing, short-circuit behavior, signed specification division,
  and the treatment of undefined operations.
- Permit acyclic function calls; reject recursion explicitly.
- Retain exhaustive verification as an independent small-domain oracle.

Gate: interpreter and static checks agree on types and arithmetic boundaries.

### 2. Implement symbolic verification

- Translate expressions into SMT integer/boolean terms and path-sensitive safety
  conditions. Inline acyclic calls initially rather than assuming unproved contracts.
- Prove precondition satisfiability separately to reject vacuous guarantees.
- Ask Z3 whether any admitted input can violate safety or a postcondition.
- Only `unsat` discharges the counterexample query; `sat` gives an input model.
  Missing solvers, malformed output, limits, errors, and `unknown` never pass.
- Replay reported counterexamples through the concrete interpreter.

Gate: agreement with exhaustive verification on a diverse finite-domain corpus,
plus full-width boundary, branch, division, and call regressions.

### 3. Gate specification changes

- Snapshot canonical function signatures, preconditions, and postconditions in a
  versioned baseline. Exclude implementation bodies and source formatting.
- Reject changed/removed contracts and signatures against the supplied baseline.
- Keep baseline creation explicit and refuse accidental overwrite.
- Explain that the baseline and verification policy must come from a trusted
  branch or protected storage; a local file alone cannot authorize its own changes.

Gate: valid refactors pass; weakened postconditions and strengthened preconditions
fail before proof acceptance.

### 4. Build the transfer proof and mutation demonstration

- Implement debit/credit policies and their joint conservation theorem.
- Add executable boundary tests, including maximum balances and denied transfers.
- Generate passing and failing mutations in a deterministic demo driver.
- Save source hashes, solver identity, exact queries, baseline identity, results,
  counterexamples, and explicit assumptions in an evidence directory.

Gate: every expected acceptance/rejection is checked by the driver, with nonzero
exit on any mismatch. Evidence can be replayed directly with the solver.

### 5. Integrate, validate, and document

- Extend the CLI without breaking the existing finite verifier or LSP.
- Add setup instructions and pinned solver dependency installation.
- Run formatting, Clippy, unit/integration tests, real solver tests, and the demo.
- Add CI coverage and publish the observed proof results and limitations.

## Subsequent product stages

These remain the roadmap after this proof demonstration, not claims of completion:

1. Compare the same workflow against Verus/Creusot before committing to a language
   foundation; measure proof effort, diagnostics, latency, and agent success.
2. Modular verification with contract-based calls, cached obligations, scalable
   data types, loops with invariants, and termination arguments.
3. Independently checked proof certificates and a precisely bounded trusted kernel.
4. Ownership, resources, effects, capabilities, and verified library interfaces.
5. Native compilation with semantic-preservation evidence and runtime benchmarks.
6. Production LSP, comment-preserving formatting, property/fuzz testing, benchmark
   baselines, package tooling, and reproducible toolchain distribution.
7. Persistence/concurrency models and a real application demonstrating isolation,
   authorization, idempotency, and crash-recovery guarantees.

Each stage must add adversarial regression tests and explicit assurance claims;
feature completeness and unrestricted automatic correctness are not assumed.

## Execution record

Completed the five execution stages above through the acceptance gate:

- [x] Checked `u64` semantics, mathematical specification integers, and acyclic calls.
- [x] Symbolic safety/contract obligations and non-vacuity checks through Z3.
- [x] Interpreter replay of solver counterexamples and finite-domain differential tests.
- [x] Canonical baseline creation/comparison with explicit provenance requirements.
- [x] Transfer theorem, seven boundary tests, and six acceptance/rejection scenarios.
- [x] Source-bound evidence export and direct replay of 46 generated SMT queries.
- [x] 25 passing tests, Clippy, formatting, documented setup, and CI configuration.

Observed results and exact assurance boundaries: [`docs/proof-results.md`](docs/proof-results.md).
The subsequent product stages remain open; this execution establishes the first
full-width verified-change demonstration, not a feature-complete language.

## Next execution: atomic changes, measurable workflows, recovery model

1. Add an in-process exact-query proof cache. Reuse only results obtained by this
   verifier session; never accept an agent-supplied cache or proof-status flag.
   Changed transitive obligations must be re-solved and tests must always rerun.
2. Package one function-body change against an exact base and contract baseline.
   Include dependency impact and reproducible inputs. Reject specification/test
   edits and changes spanning more than one function in this chunk format.
3. Compose disjoint chunks structurally, detect same-function conflicts and stale
   bases, and verify the complete combined program. Demonstrate individually valid
   chunks whose combination violates a global invariant and must be rejected.
4. Benchmark fixed change workloads with tests-only, cold proof, and session-reused
   proof feedback. Record detection, false rejections, wall time, query counts,
   source hashes, and environment. Publish observations rather than infer agent
   productivity from synthetic changes. Supply tasks for later actual agent runs.
5. Prove a recovery state-transition model: before/after atomic visibility,
   conservation, authorization, and idempotent replay under explicit intact-journal
   and atomic commit-record assumptions. Do not equate this with a proved filesystem.
6. Run adversarial chunk/cache tests, execute benchmarks and recovery proofs, save
   evidence, and document remaining assurance gaps and next production milestones.

### Results of this execution

- Implemented exact-query session reuse, source-bound function-body chunks,
  structural composition, dependency-impact reports, and complete combined proofs.
- Demonstrated successful structural integration despite a constructed textual
  conflict, order-independent composition, stale/tampered artifact rejection, and
  rejection of individually valid but jointly invalid changes.
- Executed a five-round, seven-case release-build benchmark: median proof feedback
  fell from 1,185.43 ms to 838.95 ms with 320 versus 210 solver queries. Both proof
  modes caught all seeded defects; example feedback missed three per round.
- Proved six recovery-model functions and six examples, including an idempotence
  theorem over 2^322 input combinations. Storage assumptions remain explicit.
- Added adversarial regression coverage and CI jobs for these workflows. Actual
  agent trials, modular contract-based proofs, native compilation, independently
  checked certificates, and a concrete durable implementation remain open.

See `docs/verified-changes.md` and `docs/assurance.md` for exact claims and limitations.

## Goal continuation: modular verification gate

Implemented optional `--modular` verification for proofs, baselines and chunks.
Callees are independently checked in dependency order; caller safety proofs use
guarded contracts and deterministic abstract functions. Concrete non-vacuity is
retained, and abstract-only failures are distinguished as insufficient contracts.
The transfer and recovery examples pass. A nine-function benchmark reduced query
size from 1,533,580 to 22,355 bytes, with caller queries unchanged after a leaf
refactor. See `docs/modular-verification.md` for the proof boundary and saved evidence.

## Goal continuation: agent, durability and native gates

- Actual stateless proposal-agent trials ran across three tasks, two feedback
  conditions and two repetitions. Both modes achieved 6/6 first-proposal repairs;
  no productivity benefit was demonstrated. Exact transcripts and grades are in
  `evidence/agent-trials/`; limitations are in `docs/agent-trials.md`.
- Implemented a paired-state append-only durable journal with OS locking,
  file/directory sync, atomic rename, persistent request identities and semantic
  integrity validation. Six crash boundaries, real subprocess deaths, corruption,
  retry, concurrency and model-boundary comparisons pass. Filesystem assumptions
  and exclusions remain explicit in `docs/durable-storage.md`.
- Implemented checked C generation plus exhaustive finite-domain native execution
  validation. The saved binary matches all 99,200 admitted example inputs;
  incorrect-translation mutations fail. This fulfills the bounded translation-
  validation path, not independent SMT certificates or full-width native proofs.
- Full integrated suite: 57 passing tests with Z3 and GCC, plus Clippy and format
  checks. Production feature completeness and the wider roadmap remain open.
# Ledger application-kernel follow-up (completed experiment)

The Verus/Rust ledger comparison is recorded in `docs/ledger-experiment.md` and
`evidence/ledger-v1/audit.json`. Fifteen original trials completed first-proposal
successfully; one transport-blocked Verus response was recovered and separately
verified without rerunning the model. Its total usage remains unknown. Seven
fully measured matched pairs used 12,076 Rust versus 18,687 Verus input tokens.
Source proofs, 1,648 native state snapshots per candidate and composed body chunks
passed, but no productivity advantage was demonstrated. The broader language
objective and independently authored effectiveness study remain open.
