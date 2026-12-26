# Multi-account application kernel

The application now supports payload-sensitive transfer identities, ordered atomic
chains, and pending-transfer post/void resolution in Rust and Verus. This is an
in-memory application kernel with explicitly scoped semantics, not a production
database or a completed language-productivity study.

## Implemented layers

1. `examples/verus/accounts.rs`: `u128` posted debit/credit counters over multiple
   positional accounts, ledger matching, no overdrafts, same-account rejection,
   unchanged failures, unrelated-account preservation and conservation.
2. `examples/verus/application.rs`: unique nonzero transfer identities, complete
   payload conflicts, exact-retry no-ops and immutable accepted-request history.
3. `examples/verus/chains.rs`: ordered tentative execution, chain boundary
   selection, rollback of financial state and identity history, first-error
   attribution, independent later chains and trailing-open-chain rejection.
4. `examples/verus/pending.rs`: active reservations derived from immutable history,
   protected outgoing funds and incoming capacity, partial/full posting, voiding,
   terminal-state exclusivity and a separate resolution-status vector.

Matched plain-Rust files use the `_rust.rs` suffix. `scripts/specialize_chains.py`
reuses the chain algorithm for the pending kernel by changing its module import
and snapshot-copy adapter. **The complete specialized Verus program is verified
again**, including all imported account and pending functions. A prior proof flag
is not used as evidence for the new composition.

The source/local distinction is recorded in
`benchmarks/application-v2/SEMANTICS.md` and `PENDING.md`, grounded in the pinned
primary sources in `docs/application-task-sources.md`. Important local choices
include positional account IDs, one no-overdraft policy, successful-only ID
retention, raw-payload retry equality, canonical inherited resolution endpoints,
and treating exact replays as successful no-ops in chains.

## Verified and observed evidence

- Retry layer: **9 verified, 0 errors**; both native arms match **203 traces /
  5,019 snapshots**. Three identity/history mutations per arm were rejected.
  Evidence: `evidence/application-retry-v2/`.
- Ordinary chains: **25 verified, 0 errors**; both native arms match **211 traces /
  1,026 batch snapshots**. Five rollback/boundary/result mutations per arm were
  rejected. Evidence: `evidence/application-chains-v1/`.
- Pending plus chains: **38 verified, 0 errors**; both native arms match **136
  traces / 1,288 batch snapshots**. Six mutations per arm were rejected, including
  reservation overcommit, double resolution, retained reservations, zero-as-full
  posting and leaked terminal state on rollback.
  Evidence: `evidence/application-pending-v2/`.

Snapshots include every account, immutable history entry, resolution status,
derived outgoing/incoming reservation and result code appropriate to that layer.
The datasets overlap and must not be added together as independent task samples.

The first retry-validation run stopped because the runner did not yet classify a
Verus loop-invariant failure as a proof rejection. The corrected v2 run is retained
alongside that partial run. Pending v2 adds explicit chain-level conservation
contracts and renames the executable admission helper to avoid collision with the
proposal guard's forbidden proof-bypass name `admit`.

Audit the stored evidence without rerunning model trials:

```sh
python3 scripts/audit_application_evidence.py \
  evidence/application-retry-v2 evidence/application-chains-v1 \
  evidence/application-pending-v2
```

## Changes and calibration

`scripts/application_changes.py` restricts proposals to named function bodies,
preserves signatures/specifications and composes disjoint chunks against exact
two-module base hashes. Stale, overlapping and tampered chunks reject. A reverse
reservation scan and iterative chain processor have been verified separately and
in combination, with identical combined source in both chunk application orders.

The harder fixed calibration protocol is `benchmarks/application-v2/PROTOCOL.md`.
It schedules two compound repairs and two structural refactors, twice per
Rust/Verus arm. Frozen inputs, preflight evidence and session records are under
`evidence/application-calibration-v1/`. The audited result is 8/8 successes in each
arm, using eight Rust proposals and ten Verus proposals; see
`docs/application-calibration-results.md`. gilt does not support this
application model: retain **0/4 tasks and eight unsupported repetition cells**.

## Remaining boundaries

The initial state must satisfy the declared account/history/status invariants.
Invocation is serialized. History copies, linear lookup and derived reservation
scans favor proof clarity rather than production throughput. The baseline chain
dispatcher is recursive; its verified iterative alternative removes that
recursion but not history-copy costs. Allocation/stack resources are not unbounded
merely because mathematical termination is proved.

The CLI parser, Rust compilation, Verus/vstd/SMT solver and OS remain trusted.
The native oracle observes finite executions and does not certify the compiler.
Filesystem durability, concurrent writers, client-side ID persistence, expiry,
replication and independently checked proof certificates are outside these source
proofs. Existing durable-storage experiments remain separate; this kernel has not
been connected to them by an end-to-end durability theorem. A subsequent native
durable adapter now replays this kernel through an atomic journal; see
`docs/durable-application.md` for crash/retry tests and its distinct trust boundary.

Task selection, adaptation, specifications and oracle remain assistant-authored.
Controlled setup effort and an independently authored effectiveness study remain
open. Neither source proofs nor successful native tests establish agent productivity.
