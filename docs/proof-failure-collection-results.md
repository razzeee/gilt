# Fresh proof collection: no repair opportunities observed

## Result

All six trials on three related record/vector transformations passed on their
first proposal. The retained-artifact audit passed with complete reported usage
and six distinct response sessions. The automatic snapshot assistant was never
invoked: zero automatic attempts and zero repairs. This is **not** a zero-percent
repair success rate; there were no failed proposals on which to evaluate it.

Reported model components: 18,014 input, 1,002 output and 319 reasoning tokens;
cache reads/writes were zero. Components are not summed into a billing metric.
No Rust comparator or unassisted counterfactual model trajectory was measured,
so these totals do not establish assurance-at-parity or avoided model work.

Inspection of all six submitted bodies confirms actual while loops, appropriate
processed/unprocessed-region invariants, preservation of generation, and updates
matching the requested suffix/window/floor transformation. Some use ghost record
snapshots; others extract the vector and generation separately. Verus accepted
the original bodies without generated facts, and all hidden executions passed.

## Decision

Do not scale the snapshot-only assistant based on these results. Its earlier four
known repairs demonstrate a narrow mechanism, while this fresh collection leaves
general repair effectiveness unmeasured. Successful new proofs are useful evidence
that these local transformations are tractable for direct Verus, not a verdict
against gilt or proof assistance generally.

The next benchmark should change algorithm families rather than repeat these
tasks: nested traversal, resizing/filtered collections, and coupled multi-function
state updates. Include first-time contract authoring and maintenance costs. Freeze
a workload based on representative requirements, retain successes as well as
failures, and avoid selecting only bugs that the current assistant can fix.
Outside task review is still required for an independent effectiveness claim.
Any discovery workload used to develop new assistance must remain separate from
the subsequent held-out comparison.

## Evidence

- Frozen protocol: `benchmarks/proof-failure-collection-v1.md`.
- Frozen source copies, hashes, references, full trial prompts, responses,
  verifier output and executions: `evidence/proof-failure-collection-v1/`.
- Reproduction: `python3 scripts/audit_proof_collection.py evidence/proof-failure-collection-v1`.
- Audit verifies protected sources, fresh session identity, reference and trial
  grades, prompt/history hashes and usage; `audit.json` reports six first-pass
  successes, no failures, and zero automatic attempts.
- This was a small assistant-authored mechanism-discovery pilot. It did not test
  browser behavior, native throughput, general application coverage, independent
  authorship, or amortized setup cost.
