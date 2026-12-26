# Agent-value pilot: affordable inputs, excessive output repetition

The subsequent [prospective checked-binding follow-up](browser-agent-value-followup-results.md)
passes its retained gates on new tasks. This original pilot remains failed.

## Frozen result

The first prospective browser-maintenance comparison **fails its combined cost
gate**. It nevertheless isolates a concrete ergonomics problem rather than a
proof-synthesis failure.

| Metric | Strict TypeScript + tests | Verified dialect + tests |
|---|---:|---:|
| Hidden-correct trials | 8/8 | 8/8 |
| Proposals | 8 | 8 |
| Input tokens | 16,074 | 17,346 |
| Output tokens | 754 | 1,039 |
| Reasoning tokens | 93 | 96 |
| Median total trial time | 5.884 s | 5.415 s |

Usage is complete for all 16 fresh sessions; cache read/write components are zero.
The verified arm's input premium is **7.91%**, output premium **37.80%**, and median
latency ratio **0.920**. The frozen gate allows at most 25% extra input and output
separately, and at most 2× median latency. Output therefore fails; adding the input
and output counts together to rescue that decision would change the protocol.
No billed-cost equivalence or stable latency advantage is claimed.

All trials succeeded immediately. There are no fresh failures here from which to
infer better agent repair or reduced escaped bugs. Both public gates rejected all
12 ordinary seeded defects (24 rejections across two arms). Verified successes also
have universal source-contract proofs; TS successes have finite behavioral evidence.

## What the submitted code shows

I inspected all 16 final bodies: they are pure, within scope, and implement the
requested changes. The audit reconstructed every prompt/history, source, public and
hidden grade, session identity and usage. It also recompiled and reran all 16 final
candidates in the sandbox; all reproduced their hidden grades.

The per-task output totals across two repetitions are:

| Change | TypeScript | Verified |
|---|---:|---:|
| Coalesced refresh | 226 | 250 |
| Drain queued refresh | 198 | 306 |
| Retry budget | 212 | 368 |
| Resize selection | 118 | 115 |

The TS drain/retry proposals use `const published` and `const restarted` to share
conditions. The verified dialect forbids locals and repeats the same expressions
across output fields. Those two tasks account for **264 of the 285 extra output
tokens**. This identifies a plausible language-ergonomics cause; it is not a causal
model-cost estimate or proof that an improved dialect will produce the same tokens.

## Evidence, preparation and limits

- Protocol: `benchmarks/browser-agent-value-v1.md`.
- Frozen actual run: `evidence/browser-agent-value-v2/`.
- Audit: `python3 scripts/audit_browser_value.py evidence/browser-agent-value-v2 --recheck`.
  The recheck already exists and is intentionally not overwritten by another run.
- 32 preflight checks passed: eight references plus 24 ordinary defect controls.
  Verified controls fail with proof counterexamples; TS controls fail behavior.
- TypeScript 5.9.3 uses strict checking and readonly inputs. Both arms see the same
  requirements, relational guarantees and boundary cases. Hidden expectations stay
  outside candidate execution. Node, solver, compiler and TS file hashes are retained.
- The earlier v1 preflight exposed reference expressions too directly. It was
  superseded **before any model request** by relational contracts. Both preflights
  remain; no threshold, oracle, model or trial schedule was changed.
- Preparation ledger: **415.23 seconds** elapsed from its declared start through
  fixture/harness development and both preflights. Earlier compiler development,
  initial protocol design and TS installation are unmeasured, not free. This is
  neither total labor nor total agent-token accounting.

These are four assistant-authored state-transition tasks, two repetitions, one
model, supplied contracts and a fixed body-edit workflow. They do not establish
independent general productivity, contract-authoring cost, total lifecycle parity
or whole-frontend usefulness. Collection merging/deduplication remains explicitly
unsupported. The proofs retain compiler/solver/runtime boundary assumptions.

## Action under the current goal

Add checked immutable scalar bindings and record shorthand, while preserving eager
initializer safety, protected interface/contract comparison and actual emitted-code
semantics. Then replay the existing TS drain/retry proposals unchanged through the
verified gate. This tests whether the observed verbosity obstacle is avoidable.

Such a replay is **engineering evidence on reused proposals**, not a new measured
agent win and not a retroactive pass for this failed gate. Any subsequent fresh
comparison must be prospectively specified and keep these results visible.

The [checked-binding implementation and replay](checked-browser-bindings.md) are
now complete: all four unchanged TS drain/retry bodies verify, and all eight unsafe
or incorrect binding controls are rejected. This does not change the pilot result.
