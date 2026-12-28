# 10: Run the search example offline

**What to build:** Use a replaceable deterministic adapter to demonstrate every state, retry and recovery after bad data.

**Requirements:** REQ-application, REQ-build

**Blocked by:** 08: Render a typed list; 09: Reject stale request completions

**Status:** ready-for-agent

- [ ] Publish manifests and separate proof and browser evidence.
- [ ] Disconnect external networking and replay empty, success, malformed, cancel and retry responses against the emitted application.
