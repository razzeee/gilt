# Verus ledger application-kernel experiment

Completed outcomes and recovery accounting: [ledger-experiment.md](ledger-experiment.md).

Completed results and transport-recovery accounting are in
[`ledger-experiment.md`](ledger-experiment.md#observed-outcome).

The next foundation experiment uses `examples/verus/ledger.rs`, with a matched
plain-Rust implementation in `examples/verus/ledger_rust.rs`. It exercises multiple
functions and persistent-in-memory state through a native stdin/stdout driver.
The protocol is frozen in `benchmarks/ledger/PROTOCOL.md`.

## Declared guarantees

- Batch admission accounts for the complete mathematical sum, even beyond `u64`.
- A single authorization/revocation/frozen decision gates the entire batch.
- Accepted batches debit amounts plus one fee, credit amounts to the recipient,
  and credit exactly that fee to the treasury.
- All intermediate executable arithmetic is safe under the function contracts.
- Sender + recipient + treasury is conserved as a mathematical integer.
- Every rejection preserves all four state fields; no partial batch is returned.
- Accepted sequence numbers increase. Old/duplicate sequence numbers do not reapply.
- Variable-length accumulation terminates under a decreasing loop measure.

The Verus specification includes a recursive sum, a proved monotonicity lemma,
helper contracts, the complete state transition contract, and an explicit rejected-
retry wrapper. A reverse-order accumulator is separately checked against the same
published contract. Disjoint implementation chunks compose under the immutable
specifications; the full merged program is reverified. Stale, conflicting and
tampered chunk metadata are rejected rather than trusting a stored proof result.

## Boundaries

This is an **in-memory application kernel**, not a completed database or production
application. The caller supplies authorization decisions. The sequence fence
prevents state replay; it does not return historical receipt data for duplicates.
An accepted empty batch still charges its fee and consumes its sequence number.
Filesystem durability, authentication, concurrent access, the CLI parser, Rust
compilation and the operating system are not proved by these source contracts.
The existing durable Rust store remains a separate experiment.

The native driver runs whole multi-request traces and is compared with a host-only
Python unbounded-integer oracle. Hidden checks cover 106 traces and 1,648 state
snapshots per candidate. Trace tests are not universal proofs; the Verus acceptance
result and behavioral acceptance result are recorded separately.

## Execution

Use the pinned Verus/Rust versions in `tools/calibration-dependencies.json` and the
sandbox prerequisites in `docs/calibration.md`. Then:

```sh
python3 -m unittest discover -s scripts -p 'test_*.py'
python3 scripts/ledger_experiment.py \
  --verus /path/to/verus-x86-linux \
  --toolchain "$HOME/.rustup/toolchains/1.98.1-x86_64-unknown-linux-gnu" \
  --out /path/to/new-evidence-directory --trials
```

Without `--trials`, validate references, seeded bugs, reverse refactors and chunk
composition. The trial mode compares Rust example feedback with Verus proof/example
feedback for three repairs and one reverse traversal refactor, twice per arm. Model
requests are measured one-step tool-denied sessions; generated code compiles and
executes only inside the probed filesystem/network/PID sandbox. Grading code and
reference artifacts are not mounted into that sandbox.

This is still assistant-authored calibration. It cannot establish general agent
productivity, controlled human specification effort or a feature-complete language.
