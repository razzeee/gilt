# Conditional browser-language direction

Status: candidate requirements, not an implemented TypeScript replacement. The
compact-proof experiment must be audited before choosing this pivot. A failed
systems-language comparison does not establish demand or speed in the browser.

## Proposed value

An agent-oriented typed language for browser state transitions, compiling to
small ES modules with checked contracts. Keep familiar expression/function syntax,
but make state invariants, effects and protected change boundaries explicit.
Integrate with existing JavaScript/TypeScript UI code initially; replacing a UI
framework is not needed to test this proposition.

The first product question is whether an agent can make a browser behavior change
with fewer escaped state bugs and reasonable total effort. Token savings alone
are insufficient if output is slow, debugging is poor or integration is expensive.

## Guarantee inventory to preserve

- **Types and defined execution:** no implicit null/undefined, coercions or unchecked
  array access inside the checked subset. Sum types require exhaustive cases;
  fallible decoding and host calls return explicit results.
- **Arithmetic:** finite-width arithmetic cannot silently wrap or lose precision.
  Verification must discharge bounds/division obligations or produce a clear
  failure. `u64` must not become a JavaScript Number; use BigInt or an independently
  specified alternative. TypeScript declaration emission cannot supply this proof.
- **Contracts:** admitted inputs satisfy preconditions; pure transitions preserve
  declared invariants and postconditions. Solver unknown/timeouts fail closed.
  Non-vacuity checks and immutable contract baselines remain required.
- **Changes:** body edits are separate from trusted contracts. Merge disjoint edits
  against an exact source revision and reverify the combined result. Cache keys
  include semantics, compiler, dependency contracts and source identity.
- **Boundary honesty:** incoming JSON/events/interop values are validated before
  entering the verified state model. DOM mutation, network response truth,
  scheduling, storage durability and arbitrary JavaScript remain host assumptions.

The current language has scalar contracts and protected changes, but lacks the
records, variants, collections and effect model this browser direction needs.
Those are real implementation costs, not features already delivered by a backend
swap. No guarantee should disappear behind an `any`-like escape hatch.

## Smallest useful architecture

1. A pure reducer consumes a typed state and typed event, returning new state plus
   declared effects. Start with records and tagged unions; specify collection
   behavior before accepting variable-length application claims.
2. A thin host executes effects and turns their completion into validated events.
   Request IDs or generation counters let the reducer reject stale responses.
   Proving rejection of stale modeled events does not prove browser scheduling.
3. A build-time verifier checks the reducer. Release ES modules contain executable
   code and boundary checks, not an SMT solver. Generated code retains source maps
   and stable diagnostic locations.
4. A TypeScript adapter exposes validated entry points and a typed event/state API.
   Unchecked interop must be explicitly marked outside the guarantee boundary.

Do not initially promise general JavaScript compatibility, arbitrary recursion,
whole-DOM proofs or universal async correctness. Keep unsupported features visible
in task coverage rather than implementing them invisibly in trusted host code.

## Agent-centric workflow

Use machine-readable diagnostics containing the obligation, relevant source range,
and a replayable counterexample when available. Provide a compact symbol/contract
inventory and changed-dependency report so an agent need not resend the project.
Offer one command for formatting, type/contract checks, focused tests and codegen;
emit separate statuses so tests never masquerade as proof. Keep LSP feedback
incremental and edits reproducible as atomic body-change chunks.

## Browser experiment before a platform investment

Freeze owner-reviewed changes in three representative interactions: stale search
responses, bounded cart totals, and failed optimistic updates. Compare against
strict TypeScript with runtime validation and credible property/browser tests.
Both arms get equivalent requirements and host adapters. Record code authored in
the unchecked host and count unsupported tasks. Include new contracts and normal
feature work, not only repairs to prebuilt proof scaffolding.

Measure separately:

- Hidden behavioral success and violated guarantees; model input/output components,
  failed attempts, authoring/setup time and external help.
- Cold compile and warm incremental checks; proof latency and diagnostics size.
- Generated module bytes, load/startup cost, event throughput and frame-time impact
  in actual browsers on the same hardware. Node alone does not establish browser
  performance; microbenchmarks do not establish UI responsiveness.
- Boundary-validation, BigInt and interop costs against the equivalent TypeScript
  implementation. Keep required checks enabled in both arms.

Before measured trials, set workload-specific latency/bundle/effort budgets with
the application owner. A preliminary engineering target is no more than 10%
regression in matched reducer throughput and no solver in the release bundle;
these are targets to test, not achieved claims. The wider study's predeclared
productivity threshold remains unchanged unless a separately versioned browser
protocol explicitly defines its own decision criteria before seeing outcomes.

## Decision rule

If the compact scalar screen earns further investigation, retain this as a future
option rather than pivoting immediately. If that screen fails its complete-data
investment gates, scope one browser vertical slice against the baseline above.
If the screen is inconclusive, document the missing evidence; do not sell a
browser rewrite as a measured win. Stop the browser direction if its essential
invariants require unchecked host work or if setup/runtime costs defeat the
owner's stated use case.
