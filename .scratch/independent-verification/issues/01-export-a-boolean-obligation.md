# 01: Export a Boolean obligation

**What to build:** Reconstruct admission and violation queries from current reviewed inputs.

**Requirements:** REQ-obligation, REQ-evidence

**Blocked by:** None (can start immediately)

**Status:** done

- [x] Detect a substituted goal or baseline in a versioned bundle.
- [x] Swap in another valid bundle and negate the current goal separately. Both checks must fail.

**Checks:** At `cfe42988`, the implementer reported four passing CLI regressions, a byte-for-byte match with Z3 query artifacts, and passing formatting and focused Clippy checks. Integration review confirmed the separate rejection cases and a clean `git diff --check`.
