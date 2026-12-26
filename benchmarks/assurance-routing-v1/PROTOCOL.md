# Assurance routing: stateful interface-context pilot

Frozen at the first successful preflight, before any model requests. This is an
assistant-authored engineering pilot on previously used application tasks, not
independent task authorship or a general effectiveness study.

## Question and treatment

Does a compact contract/interface view of Rust/Verus modules reduce agent effort
on stateful verified changes? This is a context-layer prototype, not automatic
proof synthesis, a new language, or a test of all possible Rust integration routes.

Use existing reservation-accounting repair and iterative-chains refactor tasks.
Both require actual collection/state behavior. Select them before new outcomes:
one behavioral repair and one loop-invariant-bearing algorithmic change.

Four conditions: Rust/full, Rust/interface, Verus/full, Verus/interface. The
interface treatment removes only noneditable executable/proof function bodies
from model context. Keep signatures, contracts, types, specification definitions,
editable bodies and requirements. The actual verifier always receives the full
composed sources. No proof assertions or invariants are generated for the model.
Apply the same context policy to Rust to avoid crediting generic prompt trimming
as a verification-language advantage. Raw diagnostics remain identical.

proof-lang is unsupported on these two stateful tasks and recorded as such; its
earlier scalar results are background, not pooled as new matched measurements.

## Fixed schedule

Two tasks × four conditions × two repetitions = 16 fresh-session trials. Rotate
conditions by task/repetition. Existing application transport, body boundary,
five-proposal limit, 120-second request and 600-second trial deadline remain.
Model: openai/gpt-6-astra#medium. Preserve interruptions and missing usage; no
outcome-dependent replacement requests. Reuse the pinned local Rust/Verus tools.

Public tests comprise the existing public scenario plus the first 32 corpus
traces; hidden evaluation uses the remainder. Store exact corpora and hashes.
This disjoint split is not a claim of independent test construction. All arms
receive the same public traces and requirements. Host-owned references are never
sent. Preflight verifies both selected references, rejects repair seeds and checks
the iterative structural requirement. Full application composition preflight is
also reused, including stale/conflicting/tampered chunks.

## Metrics and prospective decision rules

Report per-condition success, proposals, input/output/reasoning/cache components,
model and controller latency, compile/proof and execution time, prompt bytes,
task-group ratios and supported coverage. No combined billing metric. Setup log
starts with this prototype; prior language/toolchain effort is unknown, not zero.
Body edit trials exclude new-contract authoring; that needs a later study.

Recommend further Rust-interface work if it preserves all 4/4 Verus successes,
reduces input >=20% versus full Verus with nonincreasing output and no >10%
median latency regression. If all trials pass first proposal, label any saving
context packaging, not proof-guided repair. Recommend assurance-at-parity follow-up
if Verus/interface also uses <=110% of Rust/interface input and output with
<=110% median latency and no lower behavioral success. Report each gate separately.

Failure is not proof that Verus or a separate language cannot win. Infrastructure
failures make affected comparisons inconclusive. Two task groups cannot support
population confidence claims. If context helps Rust equally, credit generic
interface tooling; consider it useful infrastructure without claiming unique
verification benefits. Do not decide to abandon proof-lang solely on unsupported
cells; use them to price the additional implementation work explicitly.
