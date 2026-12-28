# 06: Create and release a bounded buffer

**What to build:** Run a native byte buffer with explicit limits, checked reads and initialized bytes. Handle creation failure and demonstrate one release on each exit.

**Requirements:** REQ-owner, REQ-storage, REQ-failure

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] Check empty and exact-budget creation, initialized bytes and rejection of reads beyond the length.
- [ ] Force creation failure and early returns. Independent counts show each successful allocation released once and no lost storage.
