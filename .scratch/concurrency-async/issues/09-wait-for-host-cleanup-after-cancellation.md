# 09: Wait for host cleanup after cancellation

**What to build:** Cancel a real host operation and delay acknowledgement. Prevent publication immediately, retain referenced storage until safe and release it once. Bound outstanding calls and never retry committed effects.

**Requirements:** REQ-effects, REQ-cancel, REQ-runtime

**Blocked by:** 03: Propagate deadlines through a scope; 04: Transfer a buffer to a child

**External blockers:** standard-library-runtime 12: Release resources after failed requests

**Triage:** ready-for-agent

Set the status to `ready-for-agent` once all external blockers are done. The tracker checks local blockers separately.

**Status:** ready-for-agent

- [ ] Delay host acknowledgement after cancellation. Block publication immediately and retain referenced storage until release exactly once.
- [ ] Enforce the outstanding-call limit and observe one committed effect even when cancellation races completion.
