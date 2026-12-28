# 02: Follow uses through branches and loops

**What to build:** Allow reuse on paths with no later read. Reject a conflict on the next iteration or through a derived view. Check early exits.

**Requirements:** REQ-live, REQ-diagnostics

**Blocked by:** 01: End a borrow after its last read

**Status:** ready-for-agent

- [ ] An early return or branch without a later use permits reuse on that path.
- [ ] A read through a derived view or on the next loop iteration keeps the borrow live across the conflicting write.
