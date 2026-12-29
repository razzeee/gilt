# 12: Extend signed range checks

**What to build:** Run i16, i32 and i64 with long and short spellings. Exhaust one i16 input, prove the wider cases and replay exact endpoint witnesses.

**Requirements:** REQ-signed, REQ-literals, REQ-exhaustive, REQ-symbolic

**Blocked by:** 11: Check signed division and remainder

**Status:** done

- [x] Exhaust i16 in ascending order. Wider inputs report incomplete enumeration and receive symbolic checks instead.
- [x] Both spellings accept each minimum and maximum. Reject adjacent invalid literals and replay exact i64 values without rounding.
