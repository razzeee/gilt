# 11: Check energy accounting

**What to build:** Use synthetic counters to test wrap, interruption and denied access.

**Requirements:** REQ-energy

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] Leave readings empty without permission. Require authorization for real data.
- [ ] Check a known wrap against hand-computed joules. Reject ambiguous intervals and missing counters as measurements.
