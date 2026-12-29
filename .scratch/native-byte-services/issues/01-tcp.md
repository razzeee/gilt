# 01: Send bytes over TCP

**What to build:** A native gilt program sends bytes from standard input to a numeric address, reports progress and closes the connection.

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

**Requirements:** REQ-tcp, REQ-host, REQ-life

- [ ] Compare exact received bytes on IPv4 and IPv6 loopback. Reject malformed addresses and ports outside 1 through 65535 before connecting.
- [ ] Test refusal, interruption, stalled peers, short writes, zero progress and reset. Preserve the deadline and accepted prefix. Avoid SIGPIPE termination and implicit reconnects.
- [ ] Check ownership, double close, early exits and descriptor counts under small budgets. Record the TCP capability and reject unsupported modes. Keep HTTP cleartext restrictions intact.
