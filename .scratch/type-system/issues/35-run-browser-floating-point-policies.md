# 35: Run browser floating-point policies

**What to build:** Check emitted JavaScript against exact binary32 and binary64 answers, including division and signed zero. Reject unsupported rounding behavior.

**Requirements:** REQ-float-targets, REQ-web

**Blocked by:** 32: Prove and review double-precision readings

**Status:** ready-for-agent

- [ ] Compare both precisions with independent rounding vectors for division, subnormal results and signed zero.
- [ ] A host unable to preserve the required behavior reports unsupported execution. Nonfinite values survive boundary encoding.
