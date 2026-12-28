# 07: Prove unsigned arithmetic

**What to build:** Prove a guarded packet calculation and replay the overflowing variant. Check mathematical sums, short circuits and call boundaries.

**Requirements:** REQ-unsigned, REQ-arithmetic, REQ-math, REQ-symbolic

**Blocked by:** 06: Check a 16-bit packet length

**Status:** ready-for-agent

- [ ] Prove a guarded increment and a contract sum beyond 65535. Removing the guard exposes 65535.
- [ ] An unselected overflowing branch stays safe. Passing an out-of-range mathematical sum into a u16 call fails.
