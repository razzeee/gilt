# 09: Diagnose unsupported requests

**What to build:** Define the trial capability list and a stable code for each known unsupported operation or limit. Include dependency and proof requirements by command.
**Requirements:** REQ-scope, REQ-gates
**Blocked by:** 08: Reject legacy source paths
**Status:** done

- [x] Exercise supported and unsupported file and project requests, flags and backends. Check codes, explanation, status and completion across human, JSON and supported JSONL output.
- [x] Request a stronger proof than supported and force a solver timeout. Distinguish unsupported and incomplete outcomes. Preserve prior outputs and execute no fallback.

At `75d8df27`, 77 focused tests and 16 smoke checks passed. The tests
distinguished `unsupported-proof` from a solver timeout and confirmed that
prior outputs survived without a fallback.

`02df2534` had the same tree. C, previous-seeded C and the direct backend
each passed all 640 cases, including the new refusals for multi-file replay,
conflicting flags and invalid arguments. Independent validation confirmed
all 411 build digests per route.

Hosted run `52594875429` at `80be42f7` differed only in the CI workflow.
Support, bootstrap and focused checks passed. The Python suite failed on
three stale assertions covering a missing solver or an `unknown` result,
a missing C compiler and the modular proof cache when the solver is missing.

At `aabf2089`, all three regressions passed locally with `ca0fae13`.
`test_driver_baseline` distinguished incomplete proofs from counterexamples
and failed tests. `test_imperative_diagnostics` checked the missing compiler
remedy. `test_proof_cache_costs` confirmed that cached and clean runs both
reported `incomplete` with `missing-dependency` when Z3 was absent.

The full Python suite ran 620 tests without failures or errors. It reported
101 skips for checks that required a reference, previous or production
compiler, retained benchmark evidence or publication checks. Standalone
execution passed on Linux x86-64 for native, JavaScript and Wasm.
