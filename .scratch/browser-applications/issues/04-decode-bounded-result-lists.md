# 04: Decode bounded result lists

**What to build:** Distinguish absent, null and empty fields.

**Requirements:** REQ-collections

**Blocked by:** 03: Decode strict JSON records

**Status:** ready-for-agent

- [ ] Enforce size, depth and item limits with precise error paths.
- [ ] Reject one oversized nested item with its exact path and without echoing the full response.
