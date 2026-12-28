# 24: Preserve checked operations under optimization

**What to build:** Compare optimized and unoptimized arithmetic, branching and traps against independent boundary cases. Report unsupported operations explicitly.

**Blocked by:** 23: Produce an optimized LLVM executable

**Status:** done

- [x] Optimized and unoptimized builds agree with independent boundary results and expected traps.
- [x] An unsupported operation fails with a diagnostic before publication.
