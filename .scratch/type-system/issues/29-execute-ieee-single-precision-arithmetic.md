# 29: Execute IEEE single-precision arithmetic

**What to build:** Test per-operation rounding, signed zero, subnormals, infinities, NaNs, comparisons and classification against independent bit patterns.

**Requirements:** REQ-float-operations, REQ-diagnostics

**Blocked by:** 28: Read single-precision measurements

**Status:** done

- [x] Check rounded results of all four operations against independent bits, including subnormal results and signed zero.
- [x] Classify NaN and infinity correctly. Check unordered comparisons and both zero signs as divisors.
