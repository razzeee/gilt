# 02: Cancel siblings on failure

**What to build:** Serialize terminal decisions, retain the first unhandled failure and report sibling outcomes in creation order. Check cancellation before start and at suspension.

**Requirements:** REQ-outcomes, REQ-cancel

**Blocked by:** 01: Join a scoped child task

**Status:** ready-for-agent

- [ ] Schedule competing cancellation, success and failure decisions. Each child reaches exactly one terminal state.
- [ ] The first unhandled failure cancels siblings before start or at suspension. Report outcomes in creation order and preserve the primary error.
