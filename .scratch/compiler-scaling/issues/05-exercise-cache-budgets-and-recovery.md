# 05: Exercise cache budgets and recovery

**What to build:** Measure temporary and retained bytes under three budgets.

**Requirements:** REQ-disk, REQ-parity

**Blocked by:** 02: Compare project edits with clean builds

**Status:** done

- [x] Compare eviction, corruption and interrupted builds with clean results.
- [x] Interrupt a write and corrupt a cache entry separately. Recovered diagnostics must match fresh builds.

All five focused tests passed again at Split commit `4323e0cfd01e8ec2adc63fe2c190e8ff03afb1f5`. The implementer reported 72 budget measurements, six recovery controls and a passing four-language smoke run. The graph workload produced no native cache entries, so the scalar workload covered native recovery.
