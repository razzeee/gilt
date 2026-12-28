# 11: Index inventory by integer key

**What to build:** Insert, replace, look up and remove in numeric key order. Preserve prior values on failure and distinguish missing items from zero stock.

**Requirements:** REQ-map, REQ-bounds

**Blocked by:** 10: Use a bounded list of items

**Status:** ready-for-agent

- [ ] Compare insert, replace, lookup, removal and ordered traversal with an independent numeric model, including zero and missing keys.
- [ ] A failed insertion at capacity leaves all entries unchanged. Replacement returns the previous value.
