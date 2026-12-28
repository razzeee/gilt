# 15: Run concurrent native search

**What to build:** Start both requests on a bounded pool. Check reversed replies, host timeout and cancellation with a local service. Verify publication and cleanup independently.

**Requirements:** REQ-adoption, REQ-publication

**Blocked by:** 11: Join two scripted search sources; 08: Run a bounded native worker pool; 09: Wait for host cleanup after cancellation

**Status:** ready-for-agent

- [ ] A loopback service observes both requests started before replying. Reverse the replies and check one publication in source order.
- [ ] Force timeout and cancellation separately. Verify retained prior results, terminal outcomes and host resource release independently.
