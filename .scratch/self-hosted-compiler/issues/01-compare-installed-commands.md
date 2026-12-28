# 01: Compare installed commands

**What to build:** Give maintainers a reproducible comparison of the installed stage and a pinned production compiler.

**Requirements:** REQ-scope

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] Inventory public commands, options, formats, supported targets and expected rejections. List standalone extensions separately.
- [ ] Run a reviewed fixture through both binaries. Preserve the command, input, exit status, streams and evidence for a deliberate mismatch.
- [ ] Distinguish failures from untested entries and document any normalized fields.
