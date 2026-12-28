# 25: Compare release builds on real policies

**What to build:** Run multi-function transfer decisions through LLVM and C with the same baseline. Check full-width results, calls and short-circuit behavior before measuring release costs.

**Blocked by:** 24: Preserve checked operations under optimization

**Status:** done

- [x] LLVM and C builds use the same reviewed transfer baseline and match full-width expectations.
- [x] A faulty policy fails before timing and receipts identify the backend used.
