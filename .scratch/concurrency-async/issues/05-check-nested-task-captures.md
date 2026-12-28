# 05: Check nested task captures

**What to build:** Follow ownership inside records and variants. Reject conflicting writable views hidden in a payload and run legal independent transfers.

**Requirements:** REQ-transfer

**Blocked by:** 04: Transfer a buffer to a child

**External blockers:** data-types-collections 03: Return a nested inventory result

**Triage:** ready-for-agent

Set the status to `ready-for-agent` once all external blockers are done. The tracker checks local blockers separately.

**Status:** ready-for-agent

- [ ] Run independent transfers of records and enum payloads through child tasks.
- [ ] Reject hidden aliases and a nested short-lived borrow with a diagnostic linking the capture to its original owner.
