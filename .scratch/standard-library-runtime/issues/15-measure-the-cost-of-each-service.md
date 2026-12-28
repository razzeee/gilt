# 15: Measure the cost of each service

**What to build:** Use Split to compare a numeric build with individual services. Check that unused network dependencies stay absent and report size, peak and retained resources.

**Requirements:** REQ-limits, REQ-modules

**Blocked by:** 02: Review host capabilities across calls; 12: Release resources after failed requests

**Status:** ready-for-agent

- [ ] Inspect the numeric program's dependencies and verify it acquires no unused network service.
- [ ] Validate results before comparing size, dependencies and peak and retained resources per service. Keep unsupported routes visible.
