# 03: Check redistribution notices

**What to build:** Reconcile project grants and notices for shipped code and linked dependencies. Identify external tools separately and require resolution and human review before distribution.

**Requirements:** REQ-licenses

**Blocked by:** 01: Inspect a GNU/Linux release candidate

**Status:** blocked

- [x] Account for project grants, shipped source, linked dependencies and runtime notices separately from external prerequisites.
- [ ] Removing a required notice or leaving a grant unresolved blocks distribution. Record the human review decision.

The local inventory found no project grants. The project must supply
`LICENSE-MIT` and `LICENSE-APACHE`. A trusted human reviewer must then
resolve any remaining obligations and record a decision for the exact
archive digest before upload.
