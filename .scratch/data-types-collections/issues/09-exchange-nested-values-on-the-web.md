# 09: Exchange nested values on the web

**What to build:** Round-trip records and typed errors through JavaScript and Wasm hosts. Reject malformed cases and unsupported exports before publication.

**Requirements:** REQ-interfaces

**Blocked by:** 03: Return a nested inventory result

**Status:** ready-for-agent

- [ ] Independent JavaScript and Wasm hosts recover nested fields and distinguish equal payloads in different cases.
- [ ] Reject a malformed case or length before mutation. An unsupported requested export preserves all prior artifacts.
