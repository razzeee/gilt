# 11: Recover from failed searches

**What to build:** Preserve labeled results after failure and let the user retry the failed query on either host.

**Requirements:** REQ-search, REQ-order, REQ-effects

**Blocked by:** 09: Fetch live catalog results

**Status:** ready-for-agent

- [ ] Use a controlled clock and transport to trigger timeout, malformed data, oversized replies and service errors. End loading only for the active request and announce failure.
- [ ] Keep the last accepted query and rows together. Edit the field and retry. Confirm a fresh ticket for the failed query and ignore the original late reply.
