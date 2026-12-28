# 07: Bound cooperative scheduling

**What to build:** Limit tasks, depth, queue length and buffered bytes. Yield between batches and keep receive and cleanup work runnable under saturation.

**Requirements:** REQ-runtime

**Blocked by:** 06: Send owned values through a bounded channel

**Status:** ready-for-agent

- [ ] Reach configured task, depth, queue and byte limits separately and report deterministic refusal.
- [ ] Under saturation, receivers and cleanup still run. A long cooperative batch yields to a waiting task.
