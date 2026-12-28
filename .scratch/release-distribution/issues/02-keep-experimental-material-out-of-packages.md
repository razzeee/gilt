# 02: Keep experimental material out of packages

**What to build:** Detect unexpected files, machine paths and stale experimental references. Audit exclusions without modifying archived evidence.

**Requirements:** REQ-content

**Blocked by:** 01: Inspect a GNU/Linux release candidate

**Status:** ready-for-agent

- [ ] Inject an unexpected file and a build-machine path separately. Both prevent package approval.
- [ ] Report stale references separately and compare archived evidence digests before and after the audit.
