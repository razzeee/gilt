# 02: Review host capabilities across calls

**What to build:** Propagate service requirements through calls and check them at startup. Invalidate affected checks after interface changes and reject unavailable targets before publication.

**Requirements:** REQ-effects, REQ-review

**Blocked by:** 01: Import a versioned output service

**Status:** ready-for-agent

- [ ] Propagate required services through helper calls and check them at startup. Compare edited library and configuration results with clean runs.
- [ ] Reject a changed protected effect or unavailable target before publication and identify the affected call.
