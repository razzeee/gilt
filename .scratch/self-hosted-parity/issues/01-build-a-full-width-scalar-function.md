# 01: Build a full-width scalar function

**What to build:** Run bool, byte and u64 inputs through the installed direct compiler.

**Requirements:** REQ-scalars, REQ-lowering

**Blocked by:** None (can start immediately)

**Status:** done

- [x] Check exact literals, locals, comparisons and results against independent answers.
- [x] Check 0, 255, 256 and the maximum u64. A value above 32 bits must survive a round trip.
