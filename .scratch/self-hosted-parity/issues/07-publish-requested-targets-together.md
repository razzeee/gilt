# 07: Publish requested targets together

**What to build:** Publish requested targets together.

**Requirements:** REQ-publication, REQ-tools

**Blocked by:** None (can start immediately)

**Status:** done

- [x] Honor target and emit selection, diagnose missing tools and unsupported options, and preserve every prior output on partial failure.
- [x] Fail the last target after staging the first and compare the entire destination with its previous contents.
