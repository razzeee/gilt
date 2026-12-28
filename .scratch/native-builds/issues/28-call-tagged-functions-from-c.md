# 28: Call tagged functions from C

**What to build:** Specify tag, padding and payload layout. Round-trip maximum-width values and reject malformed pairs through an independent caller.

**Blocked by:** 10: Run tagged values and matches; 27: Reject invalid foreign calls safely

**Status:** done

- [x] A C client verifies documented tag offsets, padding and payload widths.
- [x] Maximum-width payloads round-trip and malformed pairs return errors.
