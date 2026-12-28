# 08: Publish the backend recommendation

**What to build:** Rebuild Split tables and dashboard from receipts.

**Requirements:** REQ-decision

**Blocked by:** 07: Test one measured compiler change

**Status:** done

- [x] Explain the tradeoffs and keep the C default pending a separate decision.
- [x] Regenerate the decision from saved receipts and check that filters exclude unequal verification scopes.

Split `3d89d5e` recommends keeping C. The saved receipt reproduced the report and dashboard byte for byte. Tests rejected mismatched proof scopes, workloads, revisions and timing methods.
