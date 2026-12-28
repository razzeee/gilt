# 08: Validate a bounded loop

**What to build:** Check array access, assertions and output within declared bounds.

**Requirements:** REQ-runtime

**Blocked by:** 05: Validate guarded arithmetic

**Status:** done

- [x] Mark any reachable excess incomplete.
- [x] Introduce an out-of-bounds write and separately exceed a loop bound. Distinguish disagreement from incomplete coverage.

**Checks:** The reviewer reported five passing runtime regressions before and after the branch merge, plus a byte regression, formatting, whitespace and scoped comment checks. Integration review at `ffb1264` confirmed that the checker covers arguments 0 through 4, rejects an out-of-bounds write even when stdout matches and reports a fifth source or machine iteration as `incomplete`.
