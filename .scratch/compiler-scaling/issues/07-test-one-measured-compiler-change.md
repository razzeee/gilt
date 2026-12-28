# 07: Test one measured compiler change

**What to build:** Test one measured compiler change.

**Requirements:** REQ-improvement

**Blocked by:** 04: Measure long-lived workspace costs; 05: Exercise cache budgets and recovery; 06: Compare equal work across backends

**Status:** done

- [x] Select the largest avoidable cost, set a target and regression budget in advance, then retain a validated reduction or document why the experiment failed.
- [x] Repeat the original negative controls under the same budgets. Reject any improvement that narrows verification.

The receipt checks confirmed that grouping Z3 queries met the timing and resource budgets. Both binaries passed the six original Split edit tests. An injected solver failure in f96 hid the f99 counterexample at x = 255 in the candidate. We rejected the change and kept gilt at `871d064`. The restored result matched the baseline byte for byte.
