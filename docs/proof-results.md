# Executed proof: a change-safe transfer policy

The plan in [`PLAN.md`](../PLAN.md) has been executed through its proof-demo gate.
The implementation is [`examples/transfer.proof`](../examples/transfer.proof).
The saved positive proof inputs and results are in [`evidence/transfer/`](../evidence/transfer/).

## The exact theorem

Let `M = 18446744073709551615`. For arbitrary `sender`, `recipient`, and `amount`
in `[0, M]` and arbitrary boolean `authorized`, define:

```text
allowed = authorized && amount <= sender && amount <= M - recipient
new_sender = debit(sender, recipient, amount, authorized)
new_recipient = credit(sender, recipient, amount, authorized)
```

The tool proves:

1. The policy functions execute without arithmetic overflow, underflow, invalid
   arguments, or contract violations.
2. `new_sender + new_recipient = sender + recipient`, using mathematical integers
   for the sums, including when the total exceeds `u64::MAX`.
3. If `allowed`, then `new_sender = sender - amount` and
   `new_recipient = recipient + amount`.
4. Otherwise both balances remain unchanged. In particular, absent authorization,
   insufficient funds, or insufficient recipient capacity cannot change balances.
5. `new_sender <= sender` and `new_recipient >= recipient`.

There are **2^193 input combinations**: three full-width 64-bit integers and a
boolean. All four functions have no preconditions, so none of those inputs is
excluded. This is a symbolic proof over that entire domain, not enumeration or
testing of a subset. The `transfer_laws` function states the joint property in its
postconditions; those are checked, not assumed.

The pair of returned balances is a mathematical transition on a consistent input
snapshot. Calling two functions does not implement an atomic database transaction.

## Observed experiment

Z3 identified itself as `Z3 version 4.15.4 - 64 bit`.

- **Original implementation:** four functions verified; seven executable boundary
  tests passed. All four admission queries returned `sat` and all four violation
  queries returned `unsat`.
- **Valid refactor:** reversing the debit branch condition and exchanging its
  branches preserved the baseline and all proofs; seven tests passed.
- **Authorization bypass:** changing the decision to accept a positive amount even
  when unauthorized was rejected. Z3 supplied `sender=1, recipient=0, amount=1,
  authorized=false`; the interpreter reproduced the contract violation.
- **Arithmetic regression:** changing debit subtraction to addition was rejected.
  A replayed counterexample was `sender=18446744073709551615, recipient=0,
  amount=1, authorized=true`, which overflows.
- **Weakened contract without a baseline:** the unchanged correct implementation
  still verified. This deliberately demonstrates why proof success alone cannot
  detect the loss of a published guarantee.
- **The same weakened contract with the original baseline:** rejected as
  `contract-changed` before solver invocation.

The demo driver checked all six outcomes and directly replayed **46 saved solver
queries**, including counterexample queries, through Z3. Source, baseline, and
query hashes were checked before replay.

The full local run is in `target/transfer-demo-final/summary.json`; the driver
recreates it in any new output directory. CI is configured to run the same
experiment and upload its complete evidence.

## Verification of the toolchain

The following checks passed locally:

- 25 Rust integration/regression tests, including the real-solver tests.
- Agreement between symbolic and exhaustive verification on 32 arithmetic and
  control-flow/call programs in the differential corpus.
- Full-width intermediate-overflow and mathematical division/remainder tests.
- Rejection of recursive contract/body dependencies, type-width mismatches,
  malformed solver output, `unknown`, nonzero solver exits, and missing solvers.
- Contract-baseline change detection and overwrite protection.
- Evidence source/hash consistency and overwrite protection.
- Rust formatting and Clippy with warnings treated as errors.

These tests increase confidence in the implementation; they do not constitute a
formal proof of the verifier itself.

## Reproduce

Follow the solver setup in [`README.md`](../README.md), then:

```sh
cargo build --locked
target/debug/gilt prove examples/transfer.proof \
  --baseline examples/transfer.contracts.json --json
python3 scripts/prove_demo.py --out target/another-transfer-demo
cargo test --locked -- --include-ignored
```

The output directory must not already exist. To inspect just the conservation
obligation from the saved successful run:

```sh
"$GILT_Z3" -smt2 evidence/transfer/transfer_laws.violation.smt2
# unsat
```

The successful run records source SHA-256
`3131b176295544b4eada36c5f3607bb9449417ef5c9ce39d3b495a71b39cc911`
and baseline SHA-256
`90e8da73735ddb1ff406782a8e50f52843c98a19e1709256a79dd27dff441a0f`.
The report contains the exact query hashes too.

## Assurance boundary

This establishes a source-level property relative to the documented semantics and
specification. Trusted components include the parser/type checker, symbolic
translation, interpreter, Z3, Rust compiler, dependencies, and host environment.
There is no independent proof-certificate checker or verified compiler backend.

The authorization boolean is supplied by the caller: this proof does not establish
who may set it. There is no proof here of authentication, tenant isolation,
concurrent transaction atomicity, durable storage, retry idempotency, crash recovery,
side-channel freedom, or generated native code. These need additional models and
implementation layers.

The baseline comparison checks exactly the supplied snapshot. Actual protection
requires obtaining that snapshot and the verification gate from trusted provenance;
an agent able to rewrite both the specification baseline and the gate can change
the acceptance criteria. The local demo holds the baseline fixed to demonstrate
the comparison, rather than claiming repository permissions were configured.
