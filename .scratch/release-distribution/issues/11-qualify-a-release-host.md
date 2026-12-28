# 11: Qualify a release host

**What to build:** Require clean native execution for the exact candidate. Keep older, translated, emulated, unavailable and cross-built evidence distinct in the support matrix.

**Requirements:** REQ-platforms

**Blocked by:** 07: Use the compiler offline on a clean host; 08: Rebuild the packaged compiler twice

**Status:** ready-for-agent

- [ ] Qualify a host only after clean installation and execution of the exact candidate on that host.
- [ ] A previous revision's passing run, emulation, translation, cross-build or unavailable runner cannot substitute for the required result.
