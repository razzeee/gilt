# Compact-proof decision

Subsequent interpretation: `docs/assurance-at-parity.md` defines a new hypothesis
following user feedback. This report's failed input-saving gates remain valid;
the current recommendation investigates assurance at comparable cost, including
Rust/Verus reuse, before pursuing the browser alternative below.

Decision: **stop the compact-scalar productivity bet under its frozen gates**.
Investigate the browser direction specified in `browser-pivot-candidate.md`.
This is a bounded investment decision, not proof that a language cannot win.

## Results

The 24 scheduled fresh-session trials finished with complete reported usage and
24 distinct response session IDs. All three arms passed all eight trials in one
proposal each. All 24 reference/incorrect-seed preflight cells met expectations.

- gilt: 11,352 input, 322 output, 128 reasoning; median controller 5.424 s.
- Rust: 11,025 input, 322 output, 150 reasoning; median controller 5.351 s.
- Verus: 12,667 input, 488 output, 256 reasoning; median controller 7.991 s.

Cache reads/writes were zero. Components are separate, not a billing total.
gilt consumed 2.97% more input than Rust and 10.38% less than Verus.
The predeclared requirement was at least 20% less than each. Correctness, output,
latency and usage-coverage gates passed; input gates failed. Task direction was
favorable on 0/4 groups against Rust and 4/4 against Verus (required 3/4 each).

Across paired task groups, gilt's input overhead against Rust ranged from
2.21% to 3.70%; its savings against Verus ranged from 4.33% to 13.36%.
Four assistant-authored tasks and two repetitions do not supply a credible
population uncertainty interval or meet the original independent study's 95%
uncertainty requirement. Those broader effectiveness claims remain unestablished.

Median final body sizes were 68, 68 and 116 bytes for gilt, Rust and Verus;
median complete candidate sizes were 232, 121 and 336.5 bytes respectively.
Compact contracts helped against Verus; they still added context relative to Rust.
References needed no manual Verus proof annotations. Every arm immediately repaired
the seed, leaving no observed proof-guided multi-attempt repair advantage. This is
compact packaging evidence, not evidence that automatic proofs reduce repair work.

## Timing, setup and guarantee limits

Retained trial records separate model time and evaluator time; evaluator time
combines verification/compilation and execution. A supplemental, post-trial profile
of 36 reference evaluations reports median gilt proof/process 35.55 ms,
Rust compilation 115.73 ms, Verus compile/proof 666.65 ms, and execution/sandbox
around 17.7–17.8 ms. These include startup and use different execution paths:
gilt's evaluator versus native comparator executables. They are not generated
runtime speed rankings or retrospective stage measurements of model proposals.

Preflight validation took 7.99 seconds. Benchmark authoring, language/toolchain
construction, specification maintenance and setup effort were not prospectively
metered; no amortized setup-cost win is claimed. Raw sources and artifacts remain
available rather than treating that work as free.

Proof arms establish their declared source contracts subject to verifier/compiler
trust assumptions. Rust passes finite generated tests, not a universal theorem.
Hidden execution validates those cases, not end-to-end compiler correctness.
The two unsupported collection/state anchors remain unsupported: 4/6 coverage is
not application readiness. No task was replaced in response to measured outcomes.

## Completion evidence checklist

- Frozen hypothesis, equivalent requirements, budgets and decision gates:
  `benchmarks/compact-proof-v1/PROTOCOL.md` and trial manifest source copies/hashes.
- Matched references, seeded defects, credible visible tests and hidden oracle:
  `scripts/compact_tasks.py`, `evidence/compact-preflight-v1/` and frozen corpus.
- Fresh sessions, complete components, attempts, generated sources and grades:
  `evidence/compact-trials-v1/` (24 trials; no failed or unknown cells to omit).
- Reconstructed source/grade/usage results and paired task groups:
  `python3 scripts/audit_compact_trials.py evidence/compact-trials-v1 --write`;
  `audit.json` reports passed. The audit uses frozen source copies.
- Separate supplemental timing: `scripts/compact_stage_profile.py` and
  `evidence/compact-stage-profile-v1/summary.json` (36 accepted evaluations).
- Decision and limitations: this report; original broad study remains unrun.
- Concrete conditional browser architecture, guarantees, speed/agent requirements,
  DOM/async/JavaScript assumptions and comparison baseline:
  `docs/browser-pivot-candidate.md`. Browser performance is a target, not a result.

The recommended next investment is one verified browser state-transition slice
with typed events, protected contracts, checked arithmetic, validated TypeScript
interop, incremental diagnostics and atomic reverified edits. Compare stale search
responses, bounded cart changes and optimistic-update rollback against strict
TypeScript with credible tests. Freeze owner-reviewed behavior before trialing it.
Building a complete TypeScript replacement is not justified by this scalar result.
