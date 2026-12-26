# Application change candidates — not a frozen effectiveness study

Status: **task design**, no solver trials authorized by this file. This is a
separate successor to ledger-v1, not additional repetitions of that experiment.
The 30-task protocol remains `../comparative-evaluation-protocol.md`.

The previous ledger kernel had a single sender/recipient pair, a sequence fence,
and one editable function per change. All measured changes were solved on the
first proposal. The next candidates require interacting state transitions and
multi-function edits. Published requirements provide external grounding; this
assistant's selection and adaptation are not independent benchmark authorship.
Primary-source research is recorded in `../../docs/application-task-sources.md`.
It pins TigerBeetle revision `0450c32b2c3c3ab6114f3402cc601341cc8192aa`.
The research is complete; independent task review and reference validation are
still pending.

The first multi-account arithmetic baseline is now implemented and checked in
`examples/verus/accounts.rs` and `accounts_rust.rs`. Its explicit local subset is
in `kernel-scope.md`; evidence is in `evidence/accounts-kernel-v1/`. Verus reported
4 verified/0 errors; both native references matched 952 traces and 3,805 state
snapshots, and three mutations were rejected in each arm. This is baseline
engineering evidence, not completion of any full candidate below or a solver
productivity trial.

## Candidate A: historical retry receipts across recovery

**Local extension, not TigerBeetle compatibility:** historical balance receipts
come from this repository's storage API. TigerBeetle ordinary matching retries
return `exists`; some failure IDs are retained and post/void operations have
specialized equivalence rules. A source-faithful candidate should instead expose
ordinary transfer-ID results first. Do not silently combine those two APIs.

Extend the batch-ledger interface from a monotonic sequence fence to persistent
request identities and replayable receipts. An exact retry must return the
original outcome even after later transfers change the current balance. Reusing
an identity with different request fields must report a conflict without changing
state. Matching must include every policy-relevant field, including the ordered
batch contents. Rejected requests need an explicit retention policy shared by
all arms, rather than inheriting one accidentally from a reference.

Change surfaces: request equality, lookup, admission, receipt construction and
recovery validation. Exercise traces with intervening accepted/rejected transfers,
empty batches, repeated rejected requests, changed authorization, changed fee,
reordered batches, and restart between original publication and retry.

Existing code: `src/storage.rs` already retains scalar-transfer request identities
and historical outcomes; `examples/verus/ledger.rs` supports batches but only
rejects stale sequences. Neither implements the combined feature. The scalar
store is useful infrastructure, not a reference solution for this task.

## Candidate B: atomic linked multi-account changes

Source-grounded boundaries: a transfer's linked flag joins it to the next;
the first unlinked transfer closes the chain. An open final chain is invalid.
The first failing member gets its specific error; other chain members get
`linked_event_failed`. Multiple chains in a request remain independent. Equal
endpoints in one transfer are rejected, while repeated accounts across different
transfers are allowed. Review retry/failed-ID metadata rollback separately from
financial rollback. Use `u128` for source-width fidelity, or explicitly document
any narrower local adaptation.

Introduce a chain of transfers over indexed accounts. All operations in a chain
must succeed together or none may publish. Later operations see earlier tentative
updates; independent chains must not share rollback scope. An identifier or
balance error in the middle must restore every affected account and prevent
partial receipt publication. Specify account aliasing and zero-amount behavior
before authoring any reference.

Change surfaces: account lookup, tentative execution, chain boundary handling,
rollback and receipt publication. Exercise overlapping accounts, repeated source
accounts, insufficient funds after earlier debits, funds made available by earlier
credits, middle/final failure, and a successful chain following a failed one.

Do not reduce this to a mathematical batch sum between two fixed accounts:
order and intermediate state are part of the required behavior.

## Candidate C: reservations with post/void exclusivity

Source-grounded resolution rules: partial posting releases the unused remainder;
full posting uses the reservation amount or `AMOUNT_MAX`, not the historical
zero-as-full convention. Resolution creates a new immutable transfer referencing
the original pending transfer. Explicit lifecycle metadata must remain consistent
with that history, rather than rewriting the original transfer flags.

Add a pending-transfer lifecycle. Reserving funds, posting a pending transfer and
voiding it are distinct transitions. Posting and voiding the same reservation
cannot both succeed. Partial posting must release unused reservation capacity
according to an explicitly selected policy. Retry identities apply independently
to the original pending operation and its resolving operation.

Change surfaces: available-balance calculation, pending records, post/void
validation, release arithmetic and replay validation. Exercise interleaved
reservations, conflicting resolutions, partial posting, duplicate resolution,
full-width limits and recovery after uncertain publication.

Timeouts are deliberately an unresolved design choice: including expiry requires
a specified clock input and ordering rule. Omitting it must be stated as a subset
of the external system, not claimed as full compatibility.

## Matched implementation and assurance boundaries

- Rust + tests and Verus + proofs/tests must implement the same observable API.
  Every final result receives identical host-owned behavioral grading.
- Verus can prove the pure state transition and replay rules. File publication,
  locking, parser behavior and the compiler remain separate trust boundaries
  unless additional proofs actually cover them.
- Use the same journal adapter for both arms when isolating proof feedback.
  Also report end-to-end crash/restart tests; those are observations, not durable
  I/O theorems. Adapter work must count toward setup effort.
- proof-lang lacks the needed application collections/loops. Record these
  candidates as unsupported there; do not implement them in trusted Rust and
  call the resulting workflow verified proof-lang coverage.
- Preserve full request/receipt state in the common oracle. Balance conservation
  alone cannot detect incorrect retries or receipt publication.

## Admission gates before a pilot can be frozen

1. Resolve each semantic choice above against pinned primary sources; label every
   departure from the source as a local benchmark choice.
2. Have a separately identified author/reviewer select and approve task briefs,
   seeds and hidden properties without access to solver responses. Record identity,
   source provenance and actual effort. A fresh session of the task-author model
   does not satisfy independent authorship.
3. Publish matched API inventories and editable multi-function surfaces. Never
   give one arm an implemented reference through its prompt.
4. Build both references and native drivers, then demonstrate seeded behavioral
   defects rejected by common hidden grading and by Verus where supported.
5. Validate crash/restart instrumentation, exact receipt comparison, conservation,
   and a seed that changes only an uninspected receipt field.
6. Freeze hashes, ordering, model/toolchain versions and resource limits before
   any solver trial. Record unsupported arms and setup/specification effort.
7. Use transport evidence with explicit incomplete usage; require the study's
   usage-coverage threshold before making consumption claims.

These three candidates are a difficulty pilot, not the required 30 independently
selected tasks. Pilot outcomes must not be pooled into the effectiveness study.

## Recommended build order

Start with multi-account ordinary transfers and explicitly scoped ID conflict
results, then add linked-chain atomicity, then reservations. This follows the
source-grounded dependency order and avoids an unreviewed merger of this repo's
historical-receipt API with TigerBeetle's result API. Keep historical receipts as
a separately labeled extension. Before implementation, settle failed-ID retention,
`exists` inside linked chains, error precedence and supported account constraints.
