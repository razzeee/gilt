# 10: Prove two-source publication decisions

**What to build:** Extend the reviewed search policy with group and source identities. Prove that only the current complete pair publishes once. Reject duplicates, stale callbacks and identity overflow.

**Requirements:** REQ-publication, REQ-assurance

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] Prove admission and publication only for the current group after distinct source completions in either order.
- [ ] Reject duplicate, cancelled, stale and overflowing identities. A faulty acceptance rule yields a replayable counterexample.
