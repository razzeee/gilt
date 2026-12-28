# 15: Replay a stale search response

**What to build:** Find and replay a stale response bug through a bounded sequence of search events starting at an initial state.

**Requirements:** REQ-history, REQ-evidence

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] Start, cancel, start another request and deliver the old response. Reject both publishing stale results and clearing the new request. Accept a correct policy.
- [ ] Show the failing history, event domains, depth and cutoffs. Document why bounded success cannot prove induction, fairness or eventual completion.
