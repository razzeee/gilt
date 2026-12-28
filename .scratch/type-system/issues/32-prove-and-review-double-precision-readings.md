# 32: Prove and review double-precision readings

**What to build:** Prove the f64 policy, reject a precision or literal change under a fixed review and compare edited proofs with clean runs.

**Requirements:** REQ-float-proof, REQ-extended-scope, REQ-review, REQ-reuse

**Blocked by:** 30: Prove a rounded f32 threshold; 31: Execute double-precision measurements

**Status:** ready-for-agent

- [ ] Prove the binary64 threshold with concrete admission. Reject changed precision or protected literal semantics.
- [ ] Compare edited and clean outcomes after a provider change and restoration, including exact witness bits and locations.
