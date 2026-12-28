# 05: Compare scanner diagnostics

**What to build:** Check token and error spans against independent pure, web and runtime fixtures.

**Requirements:** REQ-scanner

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] Preserve unsupported cases and minimize disagreements.
- [ ] Change an expected span by one byte and require a localized failure even if both scanners agree.
