# 03: Check redistribution notices

**What to build:** Reconcile project grants and notices for shipped code and linked dependencies. Identify external tools separately and require resolution and human review before distribution.

**Requirements:** REQ-licenses

**Blocked by:** 01: Inspect a GNU/Linux release candidate

**Status:** blocked

- [x] Account for project grants, shipped source, linked dependencies and runtime notices separately from external prerequisites.
- [ ] Removing a required notice or leaving a grant unresolved blocks distribution. Record the human review decision.

At `3f42fd5e`, the check requires the project to commit `LICENSE-MIT`
and `LICENSE-APACHE`. The local inventory found neither grant. A trusted
human reviewer must resolve any remaining obligations and approve each
archive digest separately. No reviewer has authorized distribution.
