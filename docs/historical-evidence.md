# Verify archived gilt sources

Run `python3 scripts/audit_evidence.py --historical` from the repository root.
The audit compares each archived source with its SHA-256 at commit
`c5db366843201ad8bc3a4a8cea3e375b9dc72a35`. It also checks the source
digests in both proof reports, all four chunk records and the workflow
benchmark. This checks file identity. See [Proof results](proof-results.md)
for solver replay.

The [archived README](../evidence/README.md) records how the original
`proof prove` run used `examples/transfer.proof`. To check the same source
with the current compiler and the original contract baseline, run:

```sh
gilt prove examples/transfer.gilt --baseline examples/transfer.contracts.json
```

This checks the contract with today's tools. Keep the archived solver
inputs and results unchanged.

Paths below are relative to `evidence/`. Each row identifies one source,
even when two sources have identical bytes. The historical audit accepts
either spelling and rejects a directory that contains both. New proof and
native validation runs write `source.gilt`.

| Recorded path | Current path |
| --- | --- |
| `transfer/source.proof` | `transfer/source.gilt` |
| `recovery/source.proof` | `recovery/source.gilt` |
| `chunks/base.proof` | `chunks/base.gilt` |
| `chunks/left.proof` | `chunks/left.gilt` |
| `chunks/right.proof` | `chunks/right.gilt` |
| `chunks/merged.proof` | `chunks/merged.gilt` |
| `chunks/reversed.proof` | `chunks/reversed.gilt` |
| `chunks/stale.proof` | `chunks/stale.gilt` |
| `chunks/global-base.proof` | `chunks/global-base.gilt` |
| `chunks/global-left.proof` | `chunks/global-left.gilt` |
| `chunks/global-right.proof` | `chunks/global-right.gilt` |

Use the suffix after `evidence/` for the two absolute paths in
`chunks/textual-conflict.txt`. The conflict markers retain their original
paths. The transfer and recovery reports bind the archived bytes through
`source_sha256`. Each chunk binds its base and candidate separately.

The frozen workload in `benchmarks/changes.json` names
`../examples/transfer.proof`. Its `base_sha256` in `workflow-benchmark.json`
identifies the same bytes as `transfer/source.gilt`. The benchmark also
binds the workload file itself through `workload_sha256`. Keep the original
workload and use the recorded revision for frozen studies. The native
transfer study binds the basename `transfer.proof` as well as the bytes.
Trial files such as `candidate.proof`, `initial-*.proof` and `u.proof`
belong to their original protocols and have no replacement in this archive.
