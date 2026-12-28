# 54: Measure the new types in Split

**What to build:** Compare equal work and full-domain costs separately. Report solver and compiler time, memory, query size, output size and runtime. Track retained memory after repeated string release.

**Requirements:** REQ-cost, REQ-string-storage, REQ-extended-scope

**Blocked by:** 05: Establish a resource baseline; 19: Build signed native calculations; 34: Run native floating-point policies; 43: Return owned native strings

**Status:** ready-for-agent

- [ ] Compare only validated equal work across variants and report full-domain work separately. Include sample counts, versions and budget regressions.
- [ ] Separate timing and profiling for clean, unchanged and edited runs. Track peak allocation and retained bytes after repeated joins, slices and releases.
