# Verified change units and feedback benchmarks

## Preview a repair

```sh
sha=$(sha256sum examples/transfer.gilt | cut -d' ' -f1)
gilt preview examples/transfer.gilt --function debit \
  --baseline examples/transfer.contracts.json --expect "$sha" \
  --body 'sender' \
  --body 'if can_transfer(sender, recipient, amount, authorized) { sender - amount } else { sender }' \
  --prove
```

Preview accepts a parseable source with a failing implementation. It checks
the source hash and protected contracts, then tries each expression against
the same original source. It trims outer whitespace. It leaves both files
unchanged. The JSON reports the original body range and affected functions,
including callers through contracts. Attempt indices start at zero.
Diagnostic offsets within an attempt count UTF-8 bytes in the candidate.

Without `--prove`, success means every candidate passed the static checks.
With `--prove`, success requires one candidate to pass the protected proof
and tests. Preview stops there. It retains up to 16 concrete failures for
this invocation and checks each input against the new preconditions before
replay. `--no-replay` disables this filter for comparisons. The verifier
still caches identical queries. A fresh command starts with empty caches.

## What a chunk means

`gilt chunk base.gilt candidate.gilt --baseline trusted.json --out chunk.json`
accepts exactly one changed function body. Both programs must type check and match
the supplied contract baseline. Tests cannot change, disappear, or reorder. The
base and entire candidate must verify and pass their tests before an artifact is
published. A failed command publishes no artifact.

A versioned artifact carries the exact base/baseline/source hashes, function name,
before/after canonical body hashes, and candidate source needed for re-verification.
It is **not a proof certificate**. No trusted `passed` bit is deserialized from it.

Whitespace and comments are not part of canonical body equality, but the artifact
is bound to the exact base bytes. Candidate formatting/comment changes outside the
body do not become part of the merged source. A new base requires regeneration.

`gilt merge base.gilt a.json b.json --baseline trusted.json --out merged.gilt`
checks all metadata against the actual inputs and re-establishes the base and each
candidate in the current verifier session. It replaces disjoint function-body
spans in the original source, preserving untouched source text. Identical changes
to one body coalesce; different changes to that body conflict. Chunk ordering does
not affect the composed source.

Finally, it proves **every function of the combined source** and runs every test.
Only then is the complete result published atomically to a new file. Existing
paths are never overwritten. This file publication is not a crash-durable Git
transaction or a runtime database transaction.

## Why individually passing changes are insufficient

The adversarial example has two functions with weak contracts (`result <= 1`),
both initially returning zero, and a global invariant `left() + right() <= 1`.
Changing either function to return one passes in isolation. Combining the two
breaks the invariant. The merge gate rejects the combined result and publishes
no merged source.

This is especially important while calls are verified by inlining: a caller can
rely on behavior stronger than a callee's published contract. The solution today
is complete combined verification, not assuming separate proofs compose.
Use `--modular` to require contract-based composition instead. The weak-contract
base in this example is then rejected before making chunks; its published
guarantees need strengthening. See `modular-verification.md`.

## Impact and reuse

Reports identify changed functions and the transitive callers that depend on them,
including dependencies in preconditions and postconditions. That list is useful
for agents and reviewers, but it is not used to skip proof obligations.

A `Verifier` session caches only `sat`/`unsat` responses obtained by that same
session, keyed by exact SMT query bytes and solver version. Changes to inlined
dependencies alter the queries automatically. Unknown/error responses are not
cached. Every source is parsed and typed, every baseline is compared, and tests
always execute. Counterexamples are still retrieved and concretely replayed.
The configured solver executable is trusted and must remain trustworthy throughout
the session, just as for uncached verification.

The cache is bounded to 4,096 entries, then cleared. It is not persisted or loaded
from agent-controlled files. Fresh CLI commands begin with fresh caches; chunk
creation/merging shares a session across its component proofs. Reports expose
`solver_queries`, `cache_hits`, and `elapsed_ms`. Query counts include model
retrieval but exclude solver-version probes. Timings include those probes.

## Executed merge demonstration

Run:

```sh
python3 scripts/chunk_demo.py --out target/new-chunk-demo
```

The driver deliberately places independent functions on the same source line.
`git merge-file` reports a textual conflict for two valid disjoint refactors;
the structural merge succeeds and proves the combined result. Reversing chunk
order produces identical bytes. A stale base is rejected before solver work.
The driver also executes the semantic-interference example above.

Observed successful two-chunk integration required 18 solver queries and reused
14 results, compared with 32 queries for the same four cold successful proofs
(base, two candidates, combined program). This is a constructed demonstration,
not a measured reduction in real-world Git conflict rates.

## Executed feedback benchmark

```sh
cargo run --locked --release -- bench-workflow benchmarks/changes.gilt.json \
  --rounds 5 --out target/new-benchmark.json
```

The versioned workload contains seven states: a base, three valid refactor states,
and three seeded defects outside the explicit boundary tests. Each round evaluates
the same sequence with:

- Static checks, baseline checks, and example tests with dynamic contracts.
- Cold symbolic verification plus those tests.
- Symbolic verification with one session-local cache plus those tests.

The method order rotates between rounds. Each session starts empty. An inconclusive
solver or infrastructure failure aborts the benchmark rather than scoring as bug
detection. The output records all observations, labels, source/workload hashes,
build mode, platform, solver identity, query counts, and timing samples.

The [original workload](../benchmarks/changes.json) used `../examples/transfer.proof`.
The [current workload](../benchmarks/changes.gilt.json) changes only that path
to `../examples/transfer.gilt`. The source bytes and contracts are unchanged.

Recorded five-round release-build results for the original workload in
[`evidence/workflow-benchmark.json`](../evidence/workflow-benchmark.json):

- Example feedback: median **1.12 ms** per workload; missed all **3/3** defects
  per round (15 missed observations over five rounds).
- Cold proof feedback: median **1,185.43 ms**; missed **0/3** defects; 320 total
  solver queries over five rounds.
- Session proof feedback: median **838.95 ms**; missed **0/3** defects; 210 solver
  queries and 110 cache hits over five rounds.
- No method rejected a valid case.

That is approximately **29.2% less proof-feedback time** and **34.4% fewer solver
queries**, relative to cold proofs on this workload. Proof remains substantially
slower than running just the examples. These figures do not establish performance
across other projects, machines, or solver versions.

## Benchmarking actual agents

A separate actual model-plus-feedback experiment is now recorded in
`agent-trials.md` and `evidence/agent-trials/`. Both conditions repaired all tasks
on the first attempt; it did not demonstrate a productivity advantage.

No actual agent runs are claimed by this benchmark. The task prompts, fixed
contracts, structured diagnostic protocol, and seeded repairs provide the inputs
for the next evaluation. A defensible paired evaluation must:

1. Fix provider/model/version, context, tools, task budget, seeds, and starting
   revision; isolate each run so agents cannot inspect reference solutions or
   the hidden evaluator.
2. Give matched runs either example feedback or proof feedback. Keep the trusted
   baseline and final proof evaluator outside the agent-editable workspace.
3. Record actual attempts, elapsed time, provider-reported tokens/cost, successful
   tasks, and final hidden verification outcomes. A no-op must not count as task
   completion merely because old contracts still hold.
4. Measure independent-chunk integration separately: accepted merges, textual and
   semantic conflicts, integration effort, and combined verification cost.
5. Report distributions across tasks/repeated runs and compare existing Rust
   verification workflows before claiming a new-language productivity advantage.

The current measurements establish a faster verification feedback mechanism and
a stronger change gate, not measured model productivity or superiority to Verus,
Creusot, Rust, or Haskell.
