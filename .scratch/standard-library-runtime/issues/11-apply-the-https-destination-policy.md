# 11: Apply the HTTPS destination policy

**What to build:** Use established host checks for certificate and hostname validity. Exercise a local test endpoint, reject disallowed destinations and keep redirects disabled by default.

**Requirements:** REQ-network, REQ-effects

**Blocked by:** 10: Fetch a bounded loopback response

**Status:** ready-for-agent

- [ ] Use a local HTTPS fixture and established host verification to accept the configured endpoint and reject invalid certificates or hostnames.
- [ ] Disallowed destinations and redirects cannot trigger a follow-up request. Restrict cleartext fixtures to loopback.
