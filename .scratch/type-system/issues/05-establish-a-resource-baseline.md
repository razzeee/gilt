# 05: Establish a resource baseline

**What to build:** Set review budgets and record existing Split controls for clean builds, unchanged checks and edits. Separate timing and profiling and retain independent expected results.

**Requirements:** REQ-cost

**Blocked by:** None (can start immediately)

**Status:** done

- [x] Record budgets before measuring, with separate CPU, elapsed time, memory, query size and artifact data.
- [x] A deliberately wrong output invalidates the comparison. Missing counters remain unavailable.

Split commit `b5a464e` set the budgets before measurement. Independent review
validated all six control phases in Split commit `316a08b`. The results are
descriptive only. I/O contention affected the run, the measured revision
remains unverified, and some counters were unavailable. Ticket 54 still
requires the full REQ-cost comparison.
