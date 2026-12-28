# 04: Validate straight-line u64 results

**What to build:** Compare final Linux x86-64 effects with independent bit-vector semantics over the admitted domain.

**Requirements:** REQ-wide, REQ-evidence

**Blocked by:** None (can start immediately)

**Status:** done

- [x] Replay a changed instruction despite a refreshed digest.
- [x] Mutate a supported operation and refresh its digest. Replay the reported input against the changed image.

**Checks:** The implementer reported seven passing translation tests and passing formatting and focused Clippy checks. Integration review at `1e6ee23` confirmed that the tests replay the changed executable after refreshing its digest and isolate an overflow mismatch at `u64::MAX`. `git diff --check` passed.
