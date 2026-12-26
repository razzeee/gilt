# Decision: pursue a Rust/Verus-based workflow

Finish this benchmark phase. Prefer a Rust/Verus integration for the next product
slice over broad gilt expansion or an immediate browser-language pivot.
This is a practical investment recommendation, not evidence of general Rust-cost
parity or a proof that a separate language cannot win.

## Final benchmark

All 12 trials completed successfully with complete usage and 15 distinct response
sessions. The audit reconstructed frozen inputs, candidate contracts, full checked
sources, verifier/native results and usage. Each mode had six trials:

- Supplied contracts: 7 proposals; 12,577 input, 1,385 output, 466 reasoning tokens;
  median controller latency 12.53 seconds.
- Authored contracts: 8 proposals; 14,906 input, 2,196 output, 455 reasoning tokens;
  median controller latency 15.39 seconds.

Cache components were zero. Authoring used 18.5% more input and 58.6% more output;
median latency was 22.8% higher. Components are separate, not a billing total.
These small samples do not establish population effects or amortized setup costs.

All three failed attempts were compilation errors from mixing Verus `int` and
`nat` branches in truncate specifications/invariants. No behavioral failure or
failed proof obligation was observed after compilation. Both nested prefix-maxima
and coupled append/revision tasks passed first proposal in both modes/repetitions.

I inspected all 12 final bodies: truncation actually pops in a loop; maxima use
genuinely nested prefix scans; append/revision checks the full-width boundary and
updates both fields or neither. Full verification checks the unchanged intended
guarantee. In authored mode, a protected wrapper proves that the declared contract
implies that guarantee. Preflight rejected both weak and false contracts, so a
model could not obtain success merely by weakening its postcondition.

## What the combined evidence supports

1. gilt's scalar proofs can be close to ordinary Rust's model-token cost.
   That remains encouraging, but application collections/state are unsupported.
2. Verus already handles collection resizing, nested loops and coupled state
   updates in these bounded tasks. Models also authored adequate contracts with
   verification feedback. That is a stronger basis for building a useful tool
   than assuming a custom language's missing features will be cheap.
3. Interface-context trimming helped modestly but did not achieve the stateful
   pilot's cost targets. Snapshot assistance repaired known cases, but fresh trials
   did not show a need for it. Neither deserves a general automation claim.
4. The latest actionable friction is specification type ergonomics. Improve
   diagnostics and authoring affordances while retaining actual Verus checking;
   do not silently coerce machine arithmetic or assume new proof facts.

## Concrete next product direction

Build one agent-facing Rust/Verus workflow around the existing kernel: protected
contracts, source-bound atomic body edits, full composed verification, concise
diagnostics and native regression tests. Keep executable Rust-shaped code and
inspectable specifications. Treat arbitrary crates, external implementations and
compiler correctness as explicit boundaries, not automatically verified assets.

Prioritize a clear specification type diagnostic for `int`/`nat` mismatches and
contract-writing feedback. Keep the narrow snapshot proposer experimental. A
working slice on an actual owner-selected change is the next deliverable; another
assistant-authored toy benchmark is not the default next step.

Do not claim this workflow is already cheaper than ordinary Rust plus tests.
The stateful comparison measured a substantial proof premium, while Rust's tests
did not provide equivalent universal assurance. Whether that premium is worthwhile
depends on the invariant's value. Owner adoption and prospectively recorded
integration/maintenance effort are still needed before a broader investment.

## Evidence and closure

- Protocol: `benchmarks/broad-proof-v1.md`.
- Audit: `python3 scripts/audit_broad_proof.py evidence/broad-proof-v1`;
  `evidence/broad-proof-v1/audit.json` reports all completed and complete usage.
- Retained preflight includes 12 reference/seed/weak/false-contract checks.
- Retained attempts include compiler errors and all successful repairs; no
  outcome-dependent substitutions or replacement trials.
- Boundary and regression tests: 68 tests passed before final reporting;
  `git diff --check` passed.
- Limits: three assistant-authored task families, two repetitions, prewritten spec
  helpers and fixed preconditions, and a supplied intended guarantee in the host
  checker. Contract authoring here is not end-to-end requirements elicitation.
  Setup timing excludes fixture design; total authoring effort remains unknown.

No additional model trials are queued by this decision. Preserve gilt as a
research artifact and leave browser-language work deferred while pursuing the
Rust/Verus integration direction.
