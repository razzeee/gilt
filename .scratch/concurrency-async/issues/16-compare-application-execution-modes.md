# 16: Compare application execution modes

**What to build:** Publish support and diagnostics for both compiler paths. Run native and browser examples. Compare validated sequential, cooperative and parallel workloads in Split for throughput, latency, queue depth and retained memory.

**Requirements:** REQ-adoption, REQ-assurance

**Blocked by:** 14: Run search through the browser event loop; 15: Run concurrent native search

**Status:** ready-for-agent

- [ ] Run documented native and browser examples and check editor diagnostics, advertised compiler subsets and refusal before publication.
- [ ] Compare validated modes in Split for throughput, cancellation latency, queue depth and retained memory. Separate proof, bounded exploration and host observations.
