# 10: Run tagged values and matches

**What to build:** Execute Option and Result matches, including nested arms. Check mixed-width payloads and reject invalid tags through the native interface.

**Blocked by:** 08: Run conditional policies

**Status:** done

- [x] Nested matches select the correct arm for each tag and preserve maximum-width payloads.
- [x] Invalid tags and out-of-range payloads fail at the native boundary.
