# 31: Execute double-precision measurements

**What to build:** Run f64 and float64 cases around 2⁵³ and compare with f32 at 2²⁴. Reject implicit changes of precision.

**Requirements:** REQ-float-types, REQ-float-operations

**Blocked by:** 29: Execute IEEE single-precision arithmetic

**Status:** ready-for-agent

- [ ] Adding one to 2²⁴ changes the binary64 value while adding one to 2⁵³ rounds back under ties to even.
- [ ] Both f64 spellings agree. Reject implicit mixed precision and preserve negative zero and subnormals.
