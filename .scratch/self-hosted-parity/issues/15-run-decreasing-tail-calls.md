# 15: Run decreasing tail calls

**What to build:** Run decreasing tail calls.

**Requirements:** REQ-tail

**Blocked by:** 02: Check arithmetic and guarded branches; 03: Call helpers with several arguments

**Status:** done

- [x] Prove the measure, retain its runtime guard and check simultaneous updates and helper calls over a million iterations on a small stack.
- [x] Check odd and even swap counts on a small stack. A nondecreasing call must fail the measure check.
