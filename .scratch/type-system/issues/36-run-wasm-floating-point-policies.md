# 36: Run Wasm floating-point policies

**What to build:** Call emitted Wasm through an independent host and check signed zeros, nonfinite results and exact threshold decisions.

**Requirements:** REQ-float-targets, REQ-web

**Blocked by:** 32: Prove and review double-precision readings

**Status:** ready-for-agent

- [ ] An independent Wasm host observes correct threshold decisions on adjacent representable inputs at both precisions.
- [ ] Check finite bits, signed zeros and infinity signs. Compare NaNs by classification.
