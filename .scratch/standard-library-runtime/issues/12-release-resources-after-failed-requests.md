# 12: Release resources after failed requests

**What to build:** Account for open handles, pending bytes and partial initialization. Exercise tiny budgets, early returns and failed transfers. Verify cleanup across repeated operations.

**Requirements:** REQ-limits

**Blocked by:** 05: Read a bounded configuration file; 10: Fetch a bounded loopback response

**External blockers:** ownership-memory 07: Move a buffer between bindings

**Triage:** ready-for-agent

Set the status to `ready-for-agent` once all external blockers are done. The tracker checks local blockers separately.

**Status:** ready-for-agent

- [ ] Exercise limits on handles, allocations, pending bytes and outstanding transfers under small budgets.
- [ ] Fail each stage of initialization and repeat early returns. Resource counts recover and each transferred handle closes once.
