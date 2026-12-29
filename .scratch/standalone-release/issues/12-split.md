# 12: Compare current Split workloads

**What to build:** Coordinate a current Split comparison of self-hosted gilt, Blood, Rust and GCC-built C. Record Rust gilt as a separate reference with its own compiler identity.
**Requirements:** REQ-split, REQ-budget
**Blocked by:** 04: Migrate external consumers; 06: Start development with the C seed
**Status:** ready-for-agent

- [ ] Verify identical workloads and independent expected results before timing. Record versions, flags, budgets and idle conditions. Check frozen protocol digests and preserve old results.
- [ ] Test one breach, two independent idle breaches and a contended repeat. Suppress unsupported claims and distinguish alpha warning from stable refusal. Require external Split evidence for actual comparisons.
