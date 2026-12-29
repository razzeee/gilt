# 02: Rename bootstrap inputs

**What to build:** Migrate bootstrap sources and their consumers, including generators, seed input lists and package inventories.
**Requirements:** REQ-paths
**Blocked by:** None
**Status:** ready-for-agent

- [ ] Match every original input digest and scanner rule. Check both rebuild routes and unpacked inventories for stale paths.
- [ ] Remove a renamed input and require a named failure even with the legacy copy present. Preserve reviewed scanner expectations.
