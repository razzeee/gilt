# Compare proof costs, runtime behavior and maintenance work in Split

**Status:** ready-for-agent

## Problem Statement

The small solver fixtures agree on status, but the comparison does not replay each solver's model. Scalar benchmarks leave the cost of tagged values unclear. Split also lists upstream Blood results for workloads without a comparable local run. Existing maintenance trials give little evidence about harder edits. Readers need to know what each measurement establishes and what remains unknown.

## Solution

Publish reproducible comparisons in Split. Require independent correctness checks before timing. Inventory the pinned Blood catalog and cover two missing workloads first. Prepare harder maintenance cases with deterministic controls. Keep model trials and access to hardware counters subject to separate approval.

## User Stories

1. As a verifier author, I want progressively larger quantified obligations, so that I can locate the first timeout.
2. As a solver maintainer, I want identical queries and budgets, so that I can reproduce a difference.
3. As a policy author, I want to replay each solver's counterexample, so that I can tell whether it exposes a real bug.
4. As a reviewer, I want weak contracts identified separately, so that I can repair the right declaration.
5. As a library author, I want scalar and tagged calls with equal behavior, so that I can measure representation cost.
6. As a web developer, I want allocation data for immediate and escaping results, so that I can test whether the engine removes temporary objects.
7. As a compiler contributor, I want malformed scanner inputs across dialects, so that I can find differences in source locations.
8. As a reader, I want each Blood suite classified, so that I can see which results came from local runs.
9. As a data engineer, I want quoted CSV fields checked independently, so that a fast parser cannot skip records.
10. As a benchmark author, I want row aggregates checked per station, so that the same total cannot hide a grouping error.
11. As a maintainer, I want repairs that touch multiple callers, so that a local fix alone cannot pass.
12. As a researcher, I want to test the scoring rules without a model, so that I can find defects before spending a trial budget.
13. As an operator, I want missing counter access reported, so that a missing reading cannot appear as zero joules.
14. As a reader, I want enough detail to rerun a comparison, so that I can check the published claim.

## Implementation Decisions

- [REQ-quantified] Freeze a size ladder for quantified array and loop obligations with valid, faulty and inadmissible cases. Record expected outcomes from independent reasoning, query digests, source spans and a small exhaustive control. Check that the selected queries retain their quantifiers.
- [REQ-solvers] Run Z3 and cvc5 on the same normalized obligations with equal wall and memory limits. Alternate order, separate fresh and paired sessions, and record solver versions, per-query outcomes, time, peak memory and first failing size. Preserve disagreement, unknown, timeout, malformed response and resource failure. Keep the production solver unchanged.
- [REQ-models] Decode each solver's own multi-argument and tagged models with exact widths. Check admission and replay the violation against source semantics. Classify abstract failures with a concrete query. Keep unreplayable, insufficient-contract and incomplete outcomes distinct.
- [REQ-unions] Pair equivalent scalar, Option and Result functions on native, JavaScript and supported Wasm routes. Check mixed-width results before timing. Separate immediate matches and escaping values, startup and steady work, and timed runs and allocation profiles. Report unavailable allocation data explicitly.
- [REQ-scanner] Compare the installed scanner and Rust on shared valid and malformed pure, web and runtime inputs. Use independent expected token spans and error locations. Record unsupported dialects and minimize confirmed mismatches without changing the original fixture.
- [REQ-catalog] Classify every suite at Blood benchmark revision `0e90979cd3e180ba52350dc0aea21c9154237f90`. Track runner availability, upstream receipt, local parity, workload differences and a reason or next action for gaps. Keep noisy, unchecked and disqualified flags and separate whole commands from per-pass figures.
- [REQ-csv] Add a local CSV comparison with quoted delimiters, doubled quotes, embedded line endings and invalid records. Check the full decoded field sequence and specified rejection behavior against an independent fixture. Compare only matching input and validation policies.
- [REQ-rows] Add a local station aggregation comparison based on 1BRC. Check per-key count, minimum, maximum and rounded mean with an independent fixed-point oracle. Record row count, validation policy and resource limits. Label reduced inputs separately and skip full runs that exceed the budget.
- [REQ-maintenance] Prepare a versioned maintenance study with a multi-module contract change and an asynchronous stale-result repair. Freeze initial programs, allowed edits, public checks, hidden mutations, budgets, stopping rules and scoring. Dry-run known repairs, plausible mistakes and attempts to weaken trusted files. Preserve historical schedules and type-name protocols. Require separate approval for every new model or token study.
- [REQ-energy] Test package energy accounting with synthetic readings, including wrap, ambiguous intervals, missing permission and interrupted runs. Record counter domain, range, units, elapsed interval, background load and completed work. Publish real paired joules per validated run only with authorized access. Never infer energy from time or request privilege changes automatically.
- [REQ-report] Publish versioned Split receipts, tables and dashboard filters with commands, tool identities, input digests, sample counts, paired uncertainty where supported, exclusions and limitations. Preserve historical evidence. Keep failures visible and exclude unequal or unvalidated work from rankings. Keep private trial material out of public artifacts.

## Testing Decisions

Keep the [self-hosted smoke check](../standalone-release/spec.md) independent
of competitors. In new Split cross-language comparisons, run self-hosted
gilt alongside Blood, Rust and C for three rounds with current tools. Verify
the identity of the installed gilt executable. The Rust competitor remains distinct from
the release reference check. Preserve locked workloads, budgets, historical
measurements and frozen protocols. Map recorded legacy filenames to renamed
`.gilt` sources and verify the original hashes before replay.

Drive public compiler and solver commands. Rebuild the Split report offline from saved receipts. Compare expected values with independent fixtures before collecting samples.

1. Change a quantified bound, swap arguments, truncate a payload and supply a model for the wrong obligation. Confirm that each control fails at the expected check.
2. Change a scanner span, omit a CSV field and merge two station keys. Reject the faulty results even if every timed implementation agrees.
3. Replay an upstream-only row and a local row with different input sizes. Ensure filters cannot combine them. Verify historical receipt digests and the catalog count.
4. Score known maintenance patches without contacting a model. Require hidden checks to reject partial repairs that pass public cases.
5. Recompute joules from hand-checked traces. With counters unavailable, require a reason and an empty measurement. Exercise report generation on a host without privileged access.

## Out of Scope

Changing the production solver or language syntax, porting every Blood suite in one release, changing host permissions, starting model trials, revising frozen studies or claiming a general language ranking.

## Further Notes

Split owns comparative results. Keep compiler correctness regressions in gilt. Treat the remaining catalog gaps as candidates for later work. A deterministic study rehearsal establishes whether the scorer distinguishes the controls. It says nothing about agent success.
