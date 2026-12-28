# 13: Narrow a packet length safely

**What to build:** Check explicit integer conversion once per operand. Return an optional byte through 255. Remove the guard and replay an out-of-range input. Preserve existing uses of convert.

**Requirements:** REQ-conversions, REQ-context, REQ-math, REQ-symbolic

**Blocked by:** 07: Prove unsigned arithmetic

**Status:** ready-for-agent

- [ ] Every length through 255 returns Some with the original byte. All other u16 values return None.
- [ ] An unguarded narrowing fails at the conversion. Preserve ordinary calls and comparisons involving convert and evaluate the operand once.
