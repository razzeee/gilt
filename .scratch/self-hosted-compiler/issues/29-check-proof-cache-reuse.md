# 29: Check proof cache reuse

**What to build:** Let contributors verify that warm proof results remain sound and measure the cost of edits.

**Requirements:** REQ-edits

**Blocked by:** 12: Prove modular calls

**Status:** ready-for-agent

- [ ] Compare diagnostics, witnesses and evidence with clean runs after changing source, dependencies, reviewed inputs, options and tools separately.
- [ ] Exercise isolated projects and a failing edit followed by repair. Never reuse a stale success.
- [ ] Report cold build and repeated edit time and peak memory separately, together with cache hits.
