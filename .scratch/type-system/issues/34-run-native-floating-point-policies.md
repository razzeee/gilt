# 34: Run native floating-point policies

**What to build:** Build the reviewed thresholds with native C. Check bit-preserving boundary formats and detect excess precision or contraction with independent vectors.

**Requirements:** REQ-float-targets, REQ-capabilities

**Blocked by:** 32: Prove and review double-precision readings

**Status:** ready-for-agent

- [ ] Independent native calls compare finite bits and zero signs, classify NaNs and round-trip nonfinite encodings in valid JSON.
- [ ] A case that differs under excess precision or fused operations produces the specified separately rounded result.
