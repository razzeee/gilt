# 09: Execute signed byte adjustments

**What to build:** Exhaust all i8 temperature and adjustment pairs. Check unary minus, the minimum literal, overflow and skipped traps against independent arithmetic.

**Requirements:** REQ-signed, REQ-literals, REQ-arithmetic, REQ-exhaustive

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] Compare all 65,536 signed byte pairs with independent sums, including positive and negative overflow.
- [ ] Accept the literal -128, reject -129 and trap on evaluated negation of the minimum. Skip the same trap in an unselected branch.
