# 03: Propagate deadlines through a scope

**What to build:** Apply the earliest monotonic deadline to children, wake waiters and distinguish timeout from cancellation. Reject unbounded host calls in deadline-required scopes.

**Requirements:** REQ-cancel, REQ-effects

**Blocked by:** 02: Cancel siblings on failure

**External blockers:** standard-library-runtime 07: Use a controllable monotonic deadline

**Triage:** ready-for-agent

Set the status to `ready-for-agent` once all external blockers are done. The tracker checks local blockers separately.

**Status:** ready-for-agent

- [ ] Script nested deadlines and wake suspended waiters at the earliest deadline. Distinguish expiry from explicit cancellation.
- [ ] Reject a host operation without bounded completion or cancellation in a deadline-required scope.
