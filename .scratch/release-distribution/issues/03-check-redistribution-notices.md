# 03: Check redistribution notices

**What to build:** Reconcile project grants and notices for shipped code and linked dependencies. Identify external tools separately and require resolution and human review before distribution.

**Requirements:** REQ-licenses

**Blocked by:** 01: Inspect a GNU/Linux release candidate

**Status:** blocked

- [x] Account for project grants, shipped source, linked dependencies and runtime notices separately from external prerequisites.
- [ ] Removing a required notice or leaving a grant unresolved blocks distribution. Record the human review decision.

At `00c98953`, the project adopted GPL-3.0-only for gilt and its embedded
runtime without a runtime exception. Third-party grants remain in force.

The [source stage](../../../docs/linux-source.md) leaves grants and
Corresponding Source obligations open. Identify linked Rust standard library
and compiler builtins code and obtain matching source for covered components.
A trusted human reviewer must resolve these gaps and approve both the exact
archive and manifest SHA-256 digests. No one has authorized distribution.
