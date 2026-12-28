# 06: Install under a user-owned prefix

**What to build:** Verify before activation, support manual extraction and validate entries, host compatibility, space and collisions. Leave unrelated files untouched.

**Requirements:** REQ-install

**Blocked by:** 05: Verify publisher and release identity

**Status:** ready-for-agent

- [ ] Run a verified installation under a nonprivileged prefix containing spaces and exercise documented manual extraction.
- [ ] Reject escaping entries, unexpected links, collisions, incompatible hosts and insufficient space before activation. Preserve unrelated files.
