# Next direction: assurance at comparable agent cost

Status: overall evaluation design, not a measured win. A first stateful context
pilot is frozen in `benchmarks/assurance-routing-v1/PROTOCOL.md`; its 16 trials
compare full/interface context in Rust and Verus. It does not yet cover cold
contract authoring, automatic proof generation or independent task review.

Follow-ups: `docs/assurance-routing-results.md` records the completed context
comparison; `docs/frame-assist-screen.md` documents checked snapshot assistance.
The fresh collection in `docs/proof-failure-collection-results.md` passed all six
trials immediately and supplied no repair opportunities. The next informative
workload needs broader algorithm families and contract-maintenance work.

## Revised investment question

Can compact verified changes provide materially stronger assurance than ordinary
Rust plus tests at comparable total agent effort? If so, does a separate language
earn its implementation and adoption cost compared with a Rust-based solution?

The compact scalar screen remains a failed test of its original 20% input-saving
gate. Its 3% input overhead versus Rust, equal output and similar latency also
justify investigating a different proposition: affordable source-level proofs.
This is a new prospective hypothesis, not a retrospective change to that gate.
Unknown-language onboarding may affect costs, but its effect has not been isolated.

## Piggybacking on Rust

The first route to investigate is a **compact authoring and feedback layer over
Verus**, using Rust-shaped executable bodies and protected specifications. Keep
generated proof scaffolding inspectable, use the actual verifier as the acceptance
gate, and map its errors back to editable bodies. Reuse the existing validated
body-change/chunk machinery before inventing another editing protocol.

There are distinct levels of Rust reuse:

1. Rust-shaped syntax and familiar types reduce learning costs, but alone supply
   no Rust compatibility or functional correctness guarantee.
2. Rust code generation can reuse native compilation and libraries. A proof about
   the input language does not automatically prove that the lowering preserves it.
3. Verus-backed checked modules can share a Rust-oriented verification/execution
   path and reduce custom compiler work. Its supported Rust subset, annotations,
   library specifications and trusted boundaries still constrain application use.
4. An ordinary Rust macro or runtime-assertion library can offer convenient syntax,
   but cannot be presented as universal static verification merely because rustc
   accepts it. Borrow checking and functional postcondition proofs are distinct.

Prefer route 3 for the next comparison. Do not promise arbitrary crates are
verified: a library call requires a verified implementation or an explicitly
trusted contract. Generated annotations must not introduce assume/admit/external
proof escapes. A wrapper that merely hides expensive manual work has not reduced
total cost; record that work in setup and maintenance accounting.

## Comparison arms and assurance accounting

- Ordinary Rust with credible property/state-machine tests: practical effort and
  behavioral baseline. Report its finite-test assurance separately.
- Direct Verus: baseline with the same protected mathematical contracts.
- Compact Rust/Verus workflow: same verifier, contracts, permitted assumptions and
  execution behavior, but concise authoring and diagnostics.
- gilt: same obligations wherever supported; retain unsupported tasks.

Compare equivalent source-level assurance among the three proof-capable arms.
Do not manufacture an equivalent-assurance Rust total by adding arbitrary test
tokens. If a Rust task needs universal contract guarantees, record the actual
verification tool/workflow it uses. Additional tests or human review are useful
but not an interchangeable proof currency.

## Workload and measurements before freezing

Use both cold authoring and later changes: introduce a contract, repair behavior,
change an invariant, and compose independently valid edits. Include at least one
record/collection state task so scalar convenience cannot hide application gaps.
Validate references and boundary-sensitive defects before model trials. Obtain
outside task review before calling the workload independent; otherwise label it
an assistant-authored engineering pilot.

Measure onboarding/documentation once per fresh project and incremental task
context separately. Give each arm sufficient canonical documentation; do not
erase necessary new-language instructions to manufacture parity. A fixed-docs
versus warmed-project comparison can test familiarity effects without assuming
them. Freeze those conditions before seeing outcomes.

Retain input/output/reasoning/cache components, failed attempts, model latency,
verification time, executable behavior, source size and supported coverage.
Prospectively log wrapper development, contract/proof authoring, reviewer help,
tool installation and maintenance. Report both initial and amortized costs at
declared change counts; unmeasured work remains unknown.

Suggested narrow continuation gate for a future protocol: gilt or the compact
Rust workflow achieves the same protected proofs and hidden behavioral success,
with no more than 10% extra input/output consumption and median controller latency
relative to the ordinary Rust behavioral baseline. Compare proof-capable arms
directly for total verification effort. These are proposed tolerances to freeze
with the workload, not a new pass label for the completed scalar screen.

## Decision sequence

First establish whether compact Rust/Verus authoring removes meaningful manual
proof/context work on matched changes. Reuse the existing scalar fixtures for
engineering smoke checks only; all-first-proposal results cannot show repair gains.
Then freeze a new stateful workload and prospective cost accounting before trials.
If a Rust-based layer supplies the benefits cheaply, prefer it to maintaining a
separate language. If gilt shows a distinct advantage, retain that route.
The browser direction remains an option after this assurance comparison, rather
than an automatic consequence of missing a token-reduction target.
