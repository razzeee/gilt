# Measure and reduce compiler costs at application scale

**Status:** ready-for-agent

## Problem Statement

The current native edit benchmark uses two functions. The large workspace benchmark measures type-check notifications without proof or code generation. Neither tells a developer how long a verified application edit takes, how much memory stays resident or when cached builds become more expensive than clean builds.

## Solution

Provide a reproducible Split workload that scales from small policies to thousands of functions. Check the same edits against clean results, measure each phase separately, and use the evidence to choose and validate one compiler improvement. Leave the backend default unchanged until an explicit decision.

## User Stories

1. As a developer, I want small and large projects with the same semantics, so that I can see where build cost grows.
2. As a maintainer, I want chain, fan-out and independent modules, so that I can distinguish dependency cost from source size.
3. As an editor user, I want an unchanged check measured separately from a body edit, so that the results describe my workflow.
4. As a reviewer, I want rejected edits and restoration compared with clean builds, so that reuse cannot conceal stale diagnostics.
5. As a compiler author, I want separate compiler and solver memory figures, so that I can locate the expensive process.
6. As an operator, I want retained memory after a long editing session, so that a small peak on one command cannot hide growth.
7. As a user with limited storage, I want temporary, output and cache bytes reported separately, so that I can choose a budget.
8. As a performance engineer, I want instrumentation outside timed samples, so that profiling cannot bias backend comparisons.
9. As a builder, I want C, direct and LLVM results on identical inputs, so that I can weigh build time against runtime.
10. As a distributor, I want unsupported workloads recorded, so that partial backend support does not look like a performance advantage.
11. As a researcher, I want raw paired samples and tool identities, so that I can reproduce a reported difference.
12. As a maintainer, I want an optimization checked against negative controls, so that a faster edit cannot weaken verification.
13. As a release owner, I want a documented default-backend decision, so that a favorable small benchmark cannot change every user's build.

## Implementation Decisions

- [REQ-corpus] Generate deterministic independent, chain and fan-out workloads at 10, 100, 1,000 and 5,000 functions. Record graph shape, source size, seed and digests. Give each size an independent oracle and a small hand-checked control. Record unsupported sizes and failures without shrinking the requested workload.
- [REQ-edits] Define clean process and empty cache, warm unchanged, leaf edit, high-fan-out edit, contract change, signature break and restoration. Record exact edit order and affected nodes. Distinguish workspace notification, single build and end-to-end project checks.
- [REQ-parity] Before timing, compare outputs, proof scope, diagnostics, exit status and publication behavior with clean builds. Include a newly unsafe call and stale-output control. Exclude mismatched samples from performance claims while retaining the failure.
- [REQ-timing] Run repeated balanced backend rounds with explicit warm-ups, independent cache roots and pinned budgets. Remove inherited profiling and cache overrides from timed environments. Collect stage timings and reuse counters in matched, separate runs. Record variance, timeouts, CPU and wall time.
- [REQ-memory] Measure compiler, solver and process-tree memory with documented accounting and units. Separate peak RSS, retained resident bytes and measured live allocations. Track repeated edits in a long-lived workspace, including restoration and idle checkpoints. Report unavailable measurements explicitly.
- [REQ-disk] Record output size, temporary peak, retained code and proof caches, eviction and available space. Vary disabled, constrained and normal cache budgets. Recover after corruption or interruption and compare with a clean build.
- [REQ-backends] Compare production C, direct and LLVM builds, plus supported installed-stage routes. Measure generated executable startup and steady work separately. Include the transfer policy, a small shared scalar subset and a scalable program. Retain the capability matrix and compare only equal work.
- [REQ-improvement] Select the largest reproducible avoidable cost from the measurements. Define a workload, target metric and regression budget before changing the compiler. Deliver one measured reduction or document a rejected experiment and retain the correct implementation. Keep the negative controls and public behavior unchanged.
- [REQ-decision] Publish reproducible Split receipts, summary and dashboard views with sample counts, tool versions, machine details, limitations and clean versus edited costs. Record an explicit recommendation on the C default, including unsupported use cases, runtime, disk and verification costs. Require separate approval to change it.

## Testing Decisions

Drive the public commands and long-lived workspace protocol from Split. Extend the native edit, workspace and publication controls. Test a tiny deterministic corpus in CI with the real compiler and solver available. Run larger workloads separately with storage and time budgets.

1. Corrupt the candidate and an expected output separately. The runner must refuse a comparison even when two backends agree on a stale result.
2. Check process accounting with known child workloads, overlapping memory use, missing counters and deliberately interrupted commands. Avoid adding independent peak values as if they were simultaneous.
3. Repeat an edit cycle under constrained and normal budgets. Compare every phase with a fresh build, including the first failed edit and final restoration.
4. Regenerate reports from receipts and verify that filters cannot mix different scopes, revisions or timing methods. Keep raw experiments outside the compiler repository.

## Out of Scope

New model trials, claims about all hardware, changing frozen protocols, automatic backend switching, requiring privileged instrumentation or making timing thresholds mandatory on shared CI runners.

## Further Notes

Split owns comparative measurements. The compiler owns behavior, counters and the measured improvement. Existing supported programs allow measurement to begin before standalone parity is complete.
