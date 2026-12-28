# 09: Activate and roll back a second version

**What to build:** Install side by side, smoke-test privately and switch atomically. Roll back or remove one version while preserving other installations, caches by version and project reviews.

**Requirements:** REQ-upgrade

**Blocked by:** 06: Install under a user-owned prefix

**Status:** ready-for-agent

- [ ] Privately check the new version, activate it, roll back and remove an inactive version. Run the selected compiler after every change.
- [ ] Keep incompatible caches separate and preserve trusted input digests, unrelated installations and user projects.
