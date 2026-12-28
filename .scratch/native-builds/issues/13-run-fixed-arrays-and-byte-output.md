# 13: Run fixed arrays and byte output

**What to build:** Execute array fill and reversal against independent results. Check out-of-range indices and reject invalid emitted bytes.

**Blocked by:** 12: Run numeric imperative programs directly

**Status:** done

- [x] Fill and reversal match independent results including boundary lengths.
- [x] Invalid indices and byte values above 255 fail. Values 0 and 255 emit exactly one byte each.
