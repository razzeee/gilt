# 54: Measure the new types in Split

**What to build:** Compare equal work and full-domain costs separately. Report solver and compiler time, memory, query size, output size and runtime. Track retained memory after repeated string release.

**Requirements:** REQ-cost, REQ-string-storage, REQ-extended-scope

**Blocked by:** 05: Establish a resource baseline; 19: Build signed native calculations; 34: Run native floating-point policies; 43: Return owned native strings

**Status:** in-progress

- [ ] Compare only validated equal work across variants and report full-domain work separately. Include sample counts, versions and budget regressions.
- [x] Separate timing and profiling for clean, unchanged and edited runs. Track peak allocation and retained bytes after repeated joins, slices and releases.

Split `c770e12d` records the five rounds in `type_cost.md` and
`results/type-cost-v1-contended.json`. The run used gilt `6d217210` with
tracked ticket changes under contention. All 19 workloads passed across
570 rows: 285 timed runs and 285 profiles. Split compared only validated
work on the shared domain and reported full-domain costs separately.
Each of the 189 metrics had five pairs across the seven comparisons.

All 15 string profiles peaked at 36 requested bytes and retained zero
bytes after 1,000 cycles of joins, slices and releases. Compiler-only CPU
and RSS, hardware counters and `functions_reused` were unavailable.
Timed string runs also lacked `cache_bytes` and `retained_disk_bytes`.

Contention rules out a budget decision. Collect five fresh pairs on an
idle host. Confirm any breach in a second idle run before reporting a
regression.

The [budget check](https://github.com/razzeee/gilt/actions/runs/52542929206)
failed at 358,559 µs against the 100,000 µs budget. The
[second session](https://github.com/razzeee/gilt/actions/runs/52552450649)
found no idle window in 60 attempts and stopped before warm-up. It supplied
no confirmation. The result remains inconclusive. Keep the original budget
and withhold performance claims pending independent idle measurements.
Under the [release policy](../../standalone-release/spec.md), a confirmed
breach requires an alpha warning and blocks stable publication.
