# 41: Join and slice labels

**What to build:** Concatenate immutable values and slice by scalar start and count. Allow an empty final slice and reject overflow, invalid bounds and excessive allocation.

**Requirements:** REQ-string-operations, REQ-string-storage

**Blocked by:** 40: Compare and measure labels

**Status:** ready-for-agent

- [ ] Joining then slicing across a multibyte boundary returns whole scalars. A zero-length slice at the end succeeds.
- [ ] Reject overflowing start plus count, a one-scalar overrun and exhausted allocation budgets without partial results.
