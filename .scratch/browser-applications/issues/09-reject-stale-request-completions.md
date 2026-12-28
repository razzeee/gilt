# 09: Reject stale request completions

**What to build:** Apply checked decisions and decoded payloads together.

**Requirements:** REQ-lifecycle

**Blocked by:** 04: Decode bounded result lists; 07: Bind and dispose form handlers

**Status:** ready-for-agent

- [ ] Ignore reversed, repeated, cancelled and remounted callbacks. Reject epoch overflow.
- [ ] Complete two requests in reverse order, then deliver an old error after remount. Only the current response may update the page.
