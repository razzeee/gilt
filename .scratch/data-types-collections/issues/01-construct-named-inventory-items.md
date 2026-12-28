# 01: Construct named inventory items

**What to build:** Run pure records with named fields, selection and immutable updates. Reject missing or duplicate fields and unrelated nominal types. Preserve browser record behavior.

**Requirements:** REQ-records, REQ-tooling

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] Construct fields in different orders, update one field and verify the original value and legacy browser result remain intact.
- [ ] Reject duplicate, missing, unknown or mistyped fields and structurally similar records with different names at the offending use.
