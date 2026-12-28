# 11: Check signed division and remainder

**What to build:** Match truncation toward zero for every sign pair. Trap on minimum divided by minus one, return zero for its remainder and reject zero divisors.

**Requirements:** REQ-signed, REQ-arithmetic, REQ-symbolic

**Blocked by:** 10: Prove a signed temperature adjustment

**Status:** ready-for-agent

- [ ] Compare signed quotient and remainder against independent truncation toward zero for all sign combinations.
- [ ] For i8, -128 divided by -1 traps and its remainder is zero. Evaluated zero divisors fail in both operations.
