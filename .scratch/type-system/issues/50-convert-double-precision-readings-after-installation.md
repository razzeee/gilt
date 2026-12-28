# 50: Convert double-precision readings after installation

**What to build:** Run the f64 threshold and checked conversions on the installed stage. Compare exact results with independently chosen bit patterns.

**Requirements:** REQ-standalone, REQ-float-conversion, REQ-float-targets

**Blocked by:** 32: Prove and review double-precision readings; 33: Convert readings explicitly; 38: Verify installed sensor readings

**Status:** ready-for-agent

- [ ] Compare installed binary64 results around 2⁵³ with independent bit patterns and verify negative zero survives precision conversion.
- [ ] Reject nonfinite and out-of-range integer conversions and replay a bad conversion guard.
