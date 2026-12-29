# 05: Define the compiler version

**What to build:** Make committed `VERSION` authoritative for the reference compiler and build metadata. Document preparation of the first alpha and subsequent patches.
**Requirements:** REQ-version
**Blocked by:** None
**Status:** ready-for-agent

- [ ] Test stable and alpha forms, month rollover and a rebuild under another date. Verify unchanged edition, CLI and ABI identifiers.
- [ ] Reject missing or conflicting versions, months `0`, `01` and `13`, negative patches and `alpha.0`. Use an example date only in tests.
