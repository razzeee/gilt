# 13: Run the native reading application

**What to build:** Read a bounded configuration, fetch a labeled integer reading, apply the reviewed policy and replace a report. Retain the prior report on invalid data, timeout or failed writes.

**Requirements:** REQ-example, REQ-review

**Blocked by:** 02: Review host capabilities across calls; 06: Replace reports after successful writes; 08: Decode and encode a shared record; 10: Fetch a bounded loopback response

**Status:** ready-for-agent

- [ ] Run the complete local configuration, reading, policy and replacement flow. Independently decode the result and check the policy proof separately.
- [ ] Malformed, oversized, timed-out and failed-write cases preserve the last accepted report. A bad policy fails without host calls.
