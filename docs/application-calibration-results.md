# Application calibration results

The fixed four-task, two-repetition calibration completed all 16 supported trials.
The retained evidence audit passed in `evidence/application-calibration-v1/audit.json`.
All final candidates matched 1,288 complete hidden snapshots each. These are four
assistant-authored tasks, not sixteen independent tasks or an independent study.

- Rust: 8/8 successful trials, eight proposals; 47,152 input tokens, 2,585 output
  tokens and 108 reported reasoning tokens.
- Verus: 8/8 successful trials, ten proposals; 134,619 input tokens, 6,749 output
  tokens and 181 reported reasoning tokens.
- All trial usage is complete. The separate transport probe used 942 input,
  11 output and 11 reported reasoning tokens. Components are retained as reported,
  not summed into a billing estimate.
- gilt: 0/4 supported tasks; all eight unsupported repetition cells remain
  in the experiment's coverage accounting.

Verus consumed about 2.85 times the input tokens. Median controller elapsed time
was 10.14 seconds for Rust and 26.70 seconds for Verus; this includes orchestration,
compilation and grading and is not a controlled runtime-performance comparison.
Setup/specification authoring effort was not prospectively measured.

## What the extra attempts did

Both Verus iterative-chain trials initially failed the conservation and exact-state
postconditions at the open-chain return. Each repair added the loop invariant
`original == model(s)`, linking the saved ghost model to the function's input.
These were missing proof facts, not demonstrated native behavioral defects.
Both compound repairs and both reverse-reservation refactors passed first proposal
in each arm. No trial needed more than two proposals.

## Structural inspection

All eight final refactor bodies were inspected in addition to the automated
structural checks. Each reservation refactor initializes its cursor to history
length, decrements before indexing, and visits entries in reverse order. Each
chain refactor uses a while-loop, advances to `next_boundary`, accumulates result
codes, and handles an open trailing chain without calling `process` or
`process_from`. No recursive dispatch remains in those replacement bodies.

The final source is retained under each trial's `hidden/` directory. Source hashes,
response hashes, immutable dependencies, frozen task inputs, public/hidden grades,
usage totals and fresh-session identities were reconstructed by:

```sh
python3 scripts/audit_application_calibration.py evidence/application-calibration-v1 --write
```

There were 19 measured response sessions including the probe. The runner survived
the harness restart; its controller lock prevented duplicate trial launches. A
legacy imported helper dependency omitted from the original archive list was
archived afterward with its hash matched against prior calibration provenance;
`audit-support.json` records this explicitly.

## Interpretation

This pilot establishes that agents can repair and refactor the verified application
while retaining its contracts. It does not establish a productivity improvement:
Rust achieved the same finite behavioral acceptance with fewer proposals and
lower reported token consumption. Verus additionally checked general contracts
over admitted states, which finite tests alone do not provide.

The application requirements are source-grounded, but task adaptation, oracle,
specifications and references share assistant authorship. The independent 30-task
study, project-scale tooling evaluation, durable application integration and
controlled setup-cost measurement remain open.

The resumed audit also requires the exact preflight inventory and checks that
Verus mutation rejection is a proof failure rather than a compiler error. The
retained run passes these strengthened checks. Session-duration accounting and
remaining scope are recorded in `application-session-audit.md`.
