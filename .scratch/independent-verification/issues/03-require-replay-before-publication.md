# 03: Require replay before publication

**What to build:** Enforce budgets and fragment support on fresh and cached builds.

**Requirements:** REQ-policy, REQ-evidence

**Blocked by:** 02: Replay Boolean proofs offline

**Status:** done

- [x] Preserve outputs on failure and expose independent verdicts in both report formats.
- [x] Exercise a missing checker, a timeout and a stale cache hit. Compare every prior artifact after failure.

**Checks:** The implementer reported 15 passing focused tests, formatting and focused Clippy checks. Integration review at `f92026c` confirmed that replay gates publication even on cache hits. The tests compare prior native, JavaScript and Wasm artifacts and the build report byte for byte. `git diff --check` passed.
