# 33: Convert readings explicitly

**What to build:** Test exact rounding, narrowing overflow, negative zero and truncation toward zero. Reject nonfinite or out-of-range integer conversions before host casts.

**Requirements:** REQ-float-conversion, REQ-conversions

**Blocked by:** 14: Convert across integer signs and widths; 31: Execute double-precision measurements

**Status:** ready-for-agent

- [ ] Check rounded integer conversion, signed zero, finite narrowing overflow and truncation of both positive and negative fractions.
- [ ] Reject NaN, infinity and out-of-range truncated values before host casts, including at the i64 limits.
