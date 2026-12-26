# Comparative evaluation: open research gate

**Status: the 30-task study has not run.** A separate
[six-task calibration](../docs/calibration.md) is recorded; its results are not
pooled into this study. The earlier bounded
engineering gates do not establish the original productivity or feature-completeness
claim. This evaluation must be completed before choosing a language foundation.

## Questions and comparisons

1. Does proof feedback improve successful changes per unit of model consumption
   relative to example feedback in the same language?
2. Does the complete workflow improve on Rust plus tests?
3. Does a new language improve on an established Rust verification workflow
   (Verus or Creusot), including specification/setup effort?

Keep these separate. A same-language feedback result cannot answer question 2 or
3. Faster SMT queries cannot stand in for model productivity.

## Tasks and prerequisites

Use a frozen suite of 30 matched changes, each repeated three times per condition:
10 policy repairs (authorization, fees, caps, rounding and admission), 10 refactors
that preserve behavior, and 10 changes that compose with another simultaneous
change. Include a small application slice with persistence and retries rather
than only expression repairs. Publish task/domain selection before any model sees
them. All arms receive identical natural-language requirements and equivalent
contracts/examples; no arm receives a reference implementation.

The present language cannot express general application state, loops or storage
effects. Mark such tasks **unsupported**, include them in coverage results, and
do not silently replace them with simpler pure functions. An application written
mostly in trusted Rust does not count as verified proof-lang application coverage.

Before trials: establish a sandbox for generated Rust and verifier code, with no
network or access to hidden grading files; pin compiler/verifier/model variants;
verify every reference and seeded task; freeze hidden properties and mutation
checks; and verify that each transport reports usage. Missing prerequisites block
that arm rather than converting it to a weaker comparison.

## Fixed execution and evaluation

- Same configured model/variant and maximum five proposals per task; maximum
  120 seconds per proposal and ten minutes per trial.
- Three repetitions for each task/arm. Rotate arm order with a published schedule.
  Do not add trials based on whether a result looks favorable.
- Report incomplete/unsupported tasks and infrastructure failures separately.
  Retain partial consumption; no replacement runs without a recorded reason.
- Restrict edits to the allowed implementation surface; host-controlled contracts,
  tests and final graders remain immutable.
- Grade all final outputs with common independent hidden behavioral properties.
  Report proof acceptance separately; tests passing is not a universal theorem.
- Include rejected proposals, examples/proof latency, model wall time, and setup
  and specification effort. Count human help explicitly.
- Store raw reported token components (input/output/reasoning/cache) separately.
  Verify their accounting semantics before computing a combined token metric.
  Require at least 95% usage coverage; otherwise token conclusions are unavailable.
- Report paired differences and uncertainty over **task groups**, not falsely
  treating repetitions of one task as independent tasks.

## Decision thresholds, set before results

A productivity success requires all of the following:

1. At least 90% of the frozen task suite is supported by the claimed workflow.
2. At least 90% of trials pass hidden evaluation, with no lower success rate than
   the comparator and no accepted seeded contract violation.
3. At least a 20% reduction in the validated model-consumption metric per hidden-
   successful change, counting consumption of failed attempts too, with a paired
   95% interval excluding zero improvement.
4. No more than a 10% median end-to-end latency regression.
5. Setup/specification effort is reported and amortized explicitly; it cannot be
   hidden in a prebuilt benchmark fixture.

Failure to meet thresholds means the claimed advantage is **not established**.
Wide uncertainty is inconclusive, not a win. If both arms solve everything on the
first proposal, report the ceiling effect and do not claim a feedback-mediated
repair advantage from a prompt-size difference. Revisions to tasks or thresholds
require a new protocol version and fresh trials; retain the original outcomes.

## Current blocking work

- Meaningfully representative application tasks exceed the current language.
- Rust and Verus body-level calibration arms and a probed execution sandbox now
  exist; project-scale application arms and a Creusot comparison do not.
- Real token reporting has been demonstrated through session messages; the
  measured pilot validates that transport before this larger evaluation.
- No independent proof certificate or full-width native-assurance implementation
  exists. Keep these as separate correctness milestones rather than assuming
  favorable productivity results would discharge them.
