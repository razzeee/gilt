# 07: Check integer arithmetic in direct builds

**What to build:** Execute byte and full-width arithmetic with checked overflow, division and remainder. Reject unsafe verified sources and preserve runtime traps.

**Blocked by:** 05: Run a direct Linux x86-64 executable

**Status:** done

- [x] Byte and full-width boundary cases match independent arithmetic, including quotient and remainder.
- [x] Verified builds reject overflow and zero divisors. Runtime checks trap unsafe operations.
