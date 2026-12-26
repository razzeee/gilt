# Assurance inventory and recovery model

“All guarantees” is tracked as explicit properties, implementations, and remaining
assumptions. A source-level theorem does not automatically cover storage, the
compiler, deployment, or the process that supplies authorization.

## Established for the current pure subset

- Static type correctness, no implicit numeric-width coercions, and exhaustive
  branch type checking.
- Checked intermediate arithmetic and safe calls for every admitted input of
  successfully verified functions.
- Contract satisfaction with non-vacuity checks, including mathematical integer
  specifications and short-circuit definedness.
- Acyclic, bounded-depth function dependencies; no source-level recursion or loops.
- Exact-baseline comparison and fail-closed handling of solver limits/errors.
- Full-program re-verification of structurally composed function-body chunks.
- Transfer conservation, authorization-preserving decisions, and correct amounts.

These remain relative to the parser, type checker, interpreter, SMT translation,
Z3, Rust compiler/dependencies, host execution, and the chosen specifications.
There is no independently checked proof kernel or native-code correctness proof.

## New recovery theorem

`examples/recovery.proof` models recovery of one transaction from an intact journal.
Its inputs are original sender/recipient balances, requested amount, authorization,
a durable commit flag, and arbitrary currently observed sender/recipient balances.
Observed balances may represent either side of a torn write.

Recovery restores original journal balances if uncommitted, or recomputes the
verified transfer result from the original journal inputs if committed. Crucially,
it does not apply the amount to the currently observed balance.

`recovery_laws` proves over **2^322 input combinations** (five `u64` inputs and two
booleans):

- Both recovered balances represent the same before/after decision.
- Their mathematical total equals the original total.
- Repeating recovery with the recovered values as the new observations produces
  the same result: replay is idempotent.
- An unauthorized request cannot change either original balance.
- All arithmetic and calls remain safe.

All six functions verified, and six executable tests passed. The tests include
committed/uncommitted torn observations, repeated credit recovery, arbitrary
observed values, denied requests, and maximum balances. Mutations that reapply
credit to the observed value or invert the commit decision were rejected with
replayed counterexamples. Saved source, baseline, and 12 SMT queries are in
[`evidence/recovery/`](../evidence/recovery/).

## Required storage assumptions

The recovery theorem assumes:

1. The original journal balances, amount, and authorization are intact and belong
   to the same transaction.
2. The commit flag is an atomic, durable fact; it cannot tear or reorder ahead of
   the required journal persistence.
3. Recovery has exclusive access to this state, and does not overwrite later
   transactions with an old journal.
4. Consumers observe the recovered pair as one logical state, after recovery
   completes, rather than observing two separate physical writes midway through it.
5. The authorization decision was correctly supplied; the language does not
   authenticate principals merely by receiving a boolean.

These assumptions are **not proved by the current program**. In particular, the
pure model does not implement storage primitives. The separate concrete journal
now implements file/directory `fsync`, atomic paired-record publication, persistent
request identities, integrity checks, and OS locking. Crash-step tests connect
its observed recovery behavior to this policy under explicit local-filesystem
assumptions; they do not prove the OS or physical crash behavior. See
[durable storage](durable-storage.md).

## Additional evidenced gates

- [Modular verification](modular-verification.md): independently verified callees,
  guarded contracts, deterministic abstract calls, concrete non-vacuity and
  fail-closed weak-contract diagnostics; transfer/recovery examples pass.
- [Actual agent trials](agent-trials.md): 12 actual bounded proposal-agent trials;
  both feedback modes succeeded on all six trials with one proposal each. No
  productivity improvement was demonstrated on this small corpus.
- [Durable storage](durable-storage.md): all six publication boundaries exercised
  by injected errors and real process exits; retry, corruption and concurrency
  tests pass. Rust policy boundary cases agree with the proved source model.
- [Native validation](native-validation.md): an actual GCC binary matched the
  interpreter on all 99,200 admitted finite-domain example inputs. Source/C/binary
  and input/output hashes are saved. This is exhaustive execution validation,
  not an independently checked proof kernel or arbitrary-width native assurance.

## Remaining engineering gates

1. Build on the implemented optional contract-based modular proofs with richer
   state types, ownership/effect/capability semantics, and reusable protocols.
2. Expand the bounded two-account journal to richer applications and stronger
   storage-system models, including physical power-loss validation.
3. Extend finite native translation validation to full-width domains or prove
   semantic preservation with an independent checker.
4. Independently checked certificates and a smaller trusted proof kernel.
5. Protected CI provenance for contracts and the verifier itself.
6. Full LSP integration, production package/runtime tooling, larger agent trials,
   comparisons against established verification tools, and runtime benchmarks.

Each established gate has a separate evidence boundary; no benchmark makes the
remaining layers safe by implication.
