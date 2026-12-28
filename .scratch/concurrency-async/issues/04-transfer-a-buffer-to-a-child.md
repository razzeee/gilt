# 04: Transfer a buffer to a child

**What to build:** Move one owner, reject later parent access and identify conflicting captures. Check immutable sharing and disallow unsupported live borrows across suspension.

**Requirements:** REQ-transfer

**Blocked by:** 01: Join a scoped child task

**External blockers:** ownership-memory 07: Move a buffer between bindings

**Triage:** ready-for-agent

Set the status to `ready-for-agent` once all external blockers are done. The tracker checks local blockers separately.

**Status:** ready-for-agent

- [ ] Move an owned buffer to one child and share sufficiently long-lived immutable data. Release each resource once.
- [ ] Reject later parent use, overlapping mutable captures and unsupported borrows across suspension. Identify both uses and the owner.
