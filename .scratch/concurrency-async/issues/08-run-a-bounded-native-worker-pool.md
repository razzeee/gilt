# 08: Run a bounded native worker pool

**What to build:** Exercise owned and nested transfers on several workers. Compare outcomes with a single worker and check that blocked senders cannot starve receivers.

**Requirements:** REQ-runtime, REQ-transfer

**Blocked by:** 07: Bound cooperative scheduling; 05: Check nested task captures

**Status:** ready-for-agent

- [ ] Compare allowed results for one and multiple workers, including nested ownership transfers and bounded worker counts.
- [ ] Saturate workers with senders and verify that receivers and cleanup still finish without conflicting writes.
