# 03: Select a view from two buffers

**What to build:** Evaluate only the selected range once. Protect every possible owner across reassignment and joins, reject escaping views and release both after last use.

**Requirements:** REQ-origins, REQ-access

**Blocked by:** 02: Follow uses through branches and loops

**Status:** ready-for-agent

- [ ] Select each input in turn. Only the chosen range is evaluated, once, and both buffers are writable after the final read.
- [ ] Reject writes to either possible owner while the selected view is live, including after reassignment. Reject a view escaping an owner's lifetime.
