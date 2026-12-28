# 40: Check final machine code independently

**What to build:** Decode a bounded subset of emitted Linux x86-64 functions independently. Check every admitted byte input against source semantics and reject a changed instruction even with a refreshed digest.

**Blocked by:** 05: Run a direct Linux x86-64 executable; 39: Identify artifacts and their evidence

**Status:** done

- [x] An independent decoder checks every admitted byte input for the supported instruction subset.
- [x] Changing an instruction and refreshing the digest still fails semantic validation.
