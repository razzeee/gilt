# 10: Prove a signed temperature adjustment

**What to build:** Prove guarded addition and negation. Replay the exact failing pair for an unsafe body while keeping contract arithmetic unbounded.

**Requirements:** REQ-signed, REQ-arithmetic, REQ-math, REQ-symbolic, REQ-diagnostics

**Blocked by:** 09: Execute signed byte adjustments

**Status:** ready-for-agent

- [ ] Prove guarded adjustment and negation with concrete admission and unbounded contract sums.
- [ ] Remove a guard under the original review. Report and replay the failing pair at the source expression.
