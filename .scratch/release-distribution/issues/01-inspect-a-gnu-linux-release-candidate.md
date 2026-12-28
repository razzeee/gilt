# 01: Inspect a GNU/Linux release candidate

**What to build:** Generate a manifest for the current x86-64 archive. Check version, revision, toolchain, target, prerequisites, file modes and digests against the extracted compiler.

**Requirements:** REQ-identity, REQ-content

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] An independent reader matches version, source, target, toolchain, locked dependencies and host prerequisites to the candidate.
- [ ] Change a file, permission or compiler version and require a mismatch naming the affected entry.
