# 01: Rename maintained programs

**What to build:** Migrate examples, test fixtures and other live sources outside bootstrap and archives. Update their test, documentation and CI path references.
**Requirements:** REQ-paths
**Blocked by:** None
**Status:** done

- [x] Compare the old and new selected program sets, source digests, trusted examples and contract values. Run the same positive and failing cases.
- [x] Reject a colliding destination and a missing manifest entry before accepting the migration. Keep the CI job selection unchanged here.

At `c8a9c17a`, all five examples kept their source hashes and contract values.
Four proofs passed. The broken example still failed at `x=255`. The renamed
workload kept all seven cases. The migration checks rejected a missing manifest
entry and a destination collision. CI kept the same jobs.
