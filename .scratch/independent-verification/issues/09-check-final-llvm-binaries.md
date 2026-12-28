# 09: Check final LLVM binaries

**What to build:** Validate the same scalar entry after linking at two optimization levels.

**Requirements:** REQ-optimized, REQ-evidence

**Blocked by:** 04: Validate straight-line u64 results

**Status:** done

- [x] Detect a changed final instruction and name trusted external boundaries.
- [x] Mutate the linked bytes while retaining the original intermediate representation. Validation must fail.

**Checks:** The implementer reported 16 passing focused tests, formatting and Clippy. Integration review at `b8f5051` confirmed that both fixed layouts check all 256 inputs and replay the changed comparison at 42 with unchanged IR. The checker reports unknown layouts as unsupported. The test skips the unoptimized image if the optimized layout is unsupported. `git diff --check` passed.
