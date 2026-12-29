# 12: Measure packet storage reuse

**What to build:** Compare a copying reader with checked reuse in Split. Verify error and byte parity before measuring copies, allocations, retained and peak memory and elapsed time.

**Requirements:** REQ-cost

**Blocked by:** 09: Reuse packet storage safely

**Status:** done

- [x] An intentionally incorrect byte or exit status prevents a performance comparison.
- [x] Record identical workload digests, timed samples and separate counts of copies, allocations, peak bytes and retained bytes.
