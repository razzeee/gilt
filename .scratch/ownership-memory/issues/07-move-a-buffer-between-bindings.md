# 07: Move a buffer between bindings

**What to build:** Invalidate the source, reject moves while borrowed and require initialization on every incoming path. Check independent copies and early return.

**Requirements:** REQ-owner, REQ-diagnostics, REQ-failure

**Blocked by:** 02: Follow uses through branches and loops; 06: Create and release a bounded buffer

**Status:** done

- [x] After a move only the destination can access the storage. Mutating an explicit copy leaves the original unchanged.
- [x] Reject a move during a live borrow and access after a conditional move without reinitialization. Check release counts on early exit.
