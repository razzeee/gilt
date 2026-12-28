# 05: Validate guarded arithmetic

**What to build:** Check argument order, comparisons, short circuits and traps across reachable paths.

**Requirements:** REQ-branches, REQ-wide

**Blocked by:** 04: Validate straight-line u64 results

**Status:** done

- [x] Separate rejected inputs from in-domain failures.
- [x] Test a zero divisor both behind a guard and on a reachable path. Check admission separately.
