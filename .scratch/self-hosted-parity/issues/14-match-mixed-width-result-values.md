# 14: Match mixed-width Result values

**What to build:** Match mixed-width Result values.

**Requirements:** REQ-tagged

**Blocked by:** 13: Pass and match Option values

**Status:** done

- [x] Run nested matches through helpers, check both return variants and reject out-of-range payloads.
- [x] Return a value above 32 bits in the wide arm and reject a value above 255 in the byte arm.
