# 05: Verify publisher and release identity

**What to build:** Rehearse authenticated provenance with test identities and verify offline. Reject a wrong publisher, revision or altered archive even after recomputing its checksum.

**Requirements:** REQ-provenance

**Blocked by:** 01: Inspect a GNU/Linux release candidate

**Status:** ready-for-agent

- [ ] Verify the exact test archive offline against an independently configured test identity and revision.
- [ ] Reject a wrong publisher, target or revision and a modified archive with a refreshed adjacent checksum.
