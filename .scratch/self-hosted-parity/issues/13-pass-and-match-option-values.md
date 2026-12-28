# 13: Pass and match Option values

**What to build:** Construct, call and return both variants through the native interface.

**Requirements:** REQ-tagged, REQ-lowering

**Blocked by:** 04: Reject invalid input records

**Status:** done

- [x] Reject malformed tags and empty payload encodings.
- [x] Round-trip None and Some at the payload limits. Reject a nonzero payload for None.
