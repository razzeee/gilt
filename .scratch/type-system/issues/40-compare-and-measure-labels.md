# 40: Compare and measure labels

**What to build:** Count scalars and UTF-8 bytes separately. Check exact equality without normalization for combining characters, emoji and embedded zeroes.

**Requirements:** REQ-string-operations

**Blocked by:** 39: Pass and return Unicode text

**Status:** ready-for-agent

- [ ] A grinning face emoji counts as one scalar and four UTF-8 bytes. Both counts use u64 and include embedded zeroes.
- [ ] Composed and decomposed accents compare unequal without normalization. Empty strings compare equal.
