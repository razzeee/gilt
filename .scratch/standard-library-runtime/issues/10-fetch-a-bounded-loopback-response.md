# 10: Fetch a bounded loopback response

**What to build:** Run a local HTTP GET with an explicit destination. Bound connection, headers, decoded body and total duration. Distinguish status, transport and timeout failures without implicit retries.

**Requirements:** REQ-network, REQ-errors

**Blocked by:** 03: Report partial byte transfers; 07: Use a controllable monotonic deadline

**Status:** ready-for-agent

- [ ] Serve valid, non-success and malformed responses on loopback. Compare body bytes and distinguish transport, status and decoding failures.
- [ ] Stall or exceed each header, body and time limit. Enforce one total deadline, close resources and count one request without retries.
