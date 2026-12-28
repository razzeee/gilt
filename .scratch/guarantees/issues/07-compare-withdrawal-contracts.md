# 07: Compare withdrawal contracts

**What to build:** Explain whether a revised promise preserves every previously admitted withdrawal and its allowed results.

**Requirements:** REQ-compat, REQ-review

**Blocked by:** 02: Check for exactly one answer

**Status:** ready-for-agent

- [ ] Compare both directions of the zero withdrawal change. Show zero as the lost input in one direction and accept the extension in the other.
- [ ] Show an old input and newly permitted wrong balance for a weaker guarantee. Accept a stronger partial guarantee without requiring a unique answer.
- [ ] Check safety and satisfiability in each revision. Claim equivalence only after both implications pass. Document an inconclusive comparison.
