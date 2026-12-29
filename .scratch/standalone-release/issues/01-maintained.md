# 01: Rename maintained programs

**What to build:** Migrate examples, test fixtures and other live sources outside bootstrap and archives. Update their test, documentation and CI path references.
**Requirements:** REQ-paths
**Blocked by:** None
**Status:** ready-for-agent

- [ ] Compare the old and new selected program sets, source digests, trusted examples and contract values. Run the same positive and failing cases.
- [ ] Reject a colliding destination and a missing manifest entry before accepting the migration. Keep the CI job selection unchanged here.
