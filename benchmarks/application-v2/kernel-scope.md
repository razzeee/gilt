# Multi-account kernel baseline: local semantic subset

Status: reference implementation and validation, **not a frozen agent task**.
Sources: `docs/application-task-sources.md`, especially S4/S5/S8. The exact
upstream revision is `0450c32b2c3c3ab6114f3402cc601341cc8192aa`.

## Implemented semantics

The state is a vector of accounts, each with a `u32` ledger and `u128` posted
debit/credit counters. Each account satisfies `debits <= credits`. A transfer
contains debit/credit vector indices, ledger and `u128` amount. Indices are local
identities rather than upstream `u128` account IDs. All accounts use the same
no-overdraft constraint; the full upstream flag combinations are not represented.

The error precedence below is a **local choice**, not upstream compatibility:

1. Either endpoint outside the vector: code 1.
2. Equal endpoints, including zero-amount transfers: code 2.
3. Either account ledger differs from the transfer ledger: code 3.
4. Amount exceeds the debit account's available credits: code 4.
5. Incrementing the credit account's credit counter overflows: code 5.
6. Otherwise code 0; increment debit-account debits and credit-account credits by
   exactly the amount. Zero amount between valid distinct endpoints succeeds.

The debit counter cannot overflow after the available-credit check because it
is bounded by the account's existing `u128` credit counter. Rejections return the
exact old vector. Accepted transfers preserve all account ledgers, length, all
unrelated account fields and the mathematical sum of `(credits - debits)`.
Cross-transfer account overlap is allowed; repeated transfer calls execute in
order, observing previous successful results. This is not retry deduplication.

## Proof and execution boundary

`examples/verus/accounts.rs` proves the transition contracts for arbitrary vector
lengths under the initial `debits <= credits` invariant. A recursive mathematical
sum and update lemmas establish conservation. The matched Rust reference is
`examples/verus/accounts_rust.rs`. Runtime parsing checks the initial balance
invariant before calling the verified transition. Parser correctness, compiler,
allocation failure and operating-system behavior are outside the source proof.

This baseline does not yet implement transfer identities, history/conflict
results, linked chains, pending counters, arbitrary account constraints,
persistence or recovery. It cannot count as full application coverage for the
planned effectiveness study. Source-width arithmetic and multiple accounts are
implemented without treating these missing features as solved.

## Reproduce

```sh
python3 scripts/accounts_kernel.py \
  --verus /path/to/verus-x86-linux \
  --toolchain "$HOME/.rustup/toolchains/1.98.1-x86_64-unknown-linux-gnu" \
  --out /path/to/new-evidence-directory
```

Use `tools/calibration-dependencies.json` for the pinned verifier/toolchain.
The command probes the sandbox, compiles both references, compares all resulting
account fields with a Python mathematical-integer oracle, and rejects three
mutations in each arm. Small-state cases exhaust endpoint combinations including
aliasing/missing indices, while sequential traces cover overlapping participants
and full-width limits. Native tests are finite observations, not compiler proofs.

The oracle and references are assistant-authored. They are baseline engineering
checks, not independently authored benchmark tasks or productivity evidence.
