# Durable pending-transfer application

`scripts/application_store.py` connects the existing native pending/chain kernel
to an append-only Linux journal. It is a bounded integration prototype. It does
not modify the frozen application semantics or the previous paired-state store.

## Atomic publication and recovery

The caller supplies a private, already durably created directory. A `Store` holds
an exclusive `flock` for its lifetime. Initialization commits genesis accounts;
each later record contains one batch identity, the complete ordered request list,
all result codes and the full kernel snapshot: accounts, immutable history,
terminal status and derived reservation totals. Each record includes a sequence,
predecessor digest and the native executable hash.

Publication writes `.pending`, flushes/fsyncs it, renames it to a sequence-numbered
file, and fsyncs the directory before returning. Recovery ignores `.pending`,
requires a contiguous committed prefix, validates schema/hashes, and replays every
batch through the native kernel from genesis. Every stored snapshot must exactly
match replay, so even a recomputed checksum cannot hide an invalid transition.
There are no separately published financial, history or status files.

The publication unit is a whole submitted batch. Independent chains retain their
kernel results, but all effects and receipts in that submission become visible
together. A chain's failure can coexist with a successful independent chain in
the same durable record. An open trailing chain remains unexecuted.

## Two identity layers

Transfer IDs retain the existing successful-only kernel history and error codes.
The storage envelope adds a distinct string **batch ID**, whose full request list
is retained even when every event fails. Exact batch retry returns its original
snapshot and result codes without reexecution; payload reuse conflicts. The old
receipt may differ from the latest state after intervening submissions. Use
`snapshot()` for the current state.

Thus a rejected transfer ID can be retried under a new batch ID as allowed by the
kernel. Retrying the original batch ID always retrieves the original receipt.
The caller must retain batch IDs across its own restarts. No garbage collection
or ID expiry is implemented.

An exception after publication starts poisons the handle: close it and reopen to
replay before retrying the same batch. Rename-before-directory-fsync is an
uncertain commit; recovery admits the complete old or new prefix under the
filesystem assumptions. Errors before publication, such as malformed input,
leave the handle usable.

## Build and use

Run from the repository root:

```sh
python3 scripts/build_application_engine.py --out /tmp/opencode/application-engine \
  --arm verus --compiler /absolute/path/to/verus
```

The build verifies the complete specialized pending/chain program and records
the compiler output, sources and executable hash. `--arm rust --compiler rustc`
builds the matching ordinary Rust engine without a proof claim.

```python
from application_store import NativeEngine, Store  # scripts/ on PYTHONPATH

engine = NativeEngine('/tmp/opencode/application-engine/engine')
with Store('/existing/private/journal', engine) as store:
    store.initialize([[1, 0, 100], [1, 0, 0]])  # once only
    receipt = store.submit('batch-1', [[[1, 1, 0, 0, 1, 1, 80], False]])
```

Requests are `[id, kind, pending_id, debit, credit, ledger, amount]`; each event
also carries a boolean linked flag. Snapshots use the existing native evidence
driver's integer-array encoding. Python JSON integers retain the full `u128`
range. Inputs enforce exact integer/boolean types and the 64-bit target's index
range. Journal records are limited to 16 MiB; no global journal-size or throughput
claim is made. Each submission replays the complete history, favoring correctness
checks over performance.

## Evidence and trust boundary

`test_application_store.py` runs actual native engines and checks injected I/O
errors and real subprocess exits at all six publication boundaries; initialization
interruption; retry receipts; post/void exclusivity and rollback; concurrent
writers and duplicate submissions; full-width counters; corruption including a
recomputed checksum; gaps; unexpected entries; and executable mismatch.

```sh
python3 scripts/validate_application_store.py --out evidence/application-store-v2 \
  --verus /absolute/path/to/verus
```

The Verus transition contracts apply to the replayed native kernel. Python journal
handling, serialization, the native input/output driver, compilation and executable
loading are trusted/tested integration code, not an end-to-end storage proof.
The executable and its path must remain immutable during use. Its hash pins a
journal to that exact binary; upgrades need a separately designed migration.

Atomic rename, truthful file/directory fsync and cooperative local Linux locking
are assumptions. Process-exit tests do not simulate physical power loss. A valid
suffix can be lost or maliciously rewritten without detection by this local hash
chain. Network filesystems, adversarial directory changes, rollback protection,
replication, expiry and client durability are outside the claim.
