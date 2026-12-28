# 24: Replay modular failures

**What to build:** Separate a concrete violation from a weak contract.

**Requirements:** REQ-counterexamples, REQ-diagnostics

**Blocked by:** 23: Prove callers through contracts

**Status:** done

- [x] Report replayable values and block success on incomplete solver replies.
- [x] Exercise a real bug, a weak contract and a solver timeout. Only the first may produce a confirmed failing input.

The installed C stage and second direct rebuild passed all eight modular
tests. Both agreed with production on a failure at the maximum u64 and a
weak contract. Clean and cached diagnostics matched. Simulated timeouts,
partial replies and safe inputs produced no confirmed counterexample.
Both direct rebuilds matched. Storage limits blocked the full suite and
Split smoke run.
