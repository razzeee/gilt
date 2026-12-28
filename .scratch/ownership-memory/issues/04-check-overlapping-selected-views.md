# 04: Check overlapping selected views

**What to build:** Compare dynamic ranges against all live views. Accept shared overlap and adjacent exclusive ranges. Reject empty, overflowing and conflicting ranges.

**Requirements:** REQ-access, REQ-origins, REQ-diagnostics

**Blocked by:** 03: Select a view from two buffers

**Status:** ready-for-agent

- [ ] Compare shared overlap and adjacent exclusive ranges with independent sets of byte positions for both possible owners.
- [ ] Reject empty, overflowing and conflicting ranges. Check dynamic guards and source locations on the failing path.
