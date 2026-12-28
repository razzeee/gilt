# 12: Check reordered programs against reviews

**What to build:** Check reordered programs against reviews.

**Requirements:** REQ-order

**Blocked by:** 11: Resolve forward calls; 05: Read trusted snapshots without Node

**Status:** done

- [x] Accept the matching independently reviewed order and reject changes to protected order even when dependency order stays the same.
- [x] Run one candidate against two independently reviewed orders and check the expected mismatch without updating either review.
