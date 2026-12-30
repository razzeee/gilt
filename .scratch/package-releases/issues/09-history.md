# 09: Show documentation version history

**What to build:** Let readers switch releases on a symbol page and inspect when the symbol appeared and how its guarantees changed.
**Requirements:** REQ-history, REQ-json, REQ-diff
**Blocked by:** 04: Detect behavioral compatibility changes; 06: Generate public API documentation
**Status:** done

- [x] Follow stable versioned symbol links and source links pinned to the selected release.
- [x] Preserve the selected symbol across versions or explain its absence. Compare introduction and contract history in HTML and JSON against release comparisons.
- [x] Add a release and confirm readers can discover it while old page bytes remain unchanged.
