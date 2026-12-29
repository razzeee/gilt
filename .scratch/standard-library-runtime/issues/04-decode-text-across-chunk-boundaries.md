# 04: Decode text across chunk boundaries

**What to build:** Carry incomplete UTF-8 between reads. Reject invalid or truncated sequences at the correct offset without exposing the full input.

**Requirements:** REQ-streams, REQ-errors

**Blocked by:** 03: Report partial byte transfers

**External blockers:** type-system 39: Pass and return Unicode text

**Triage:** ready-for-agent

Set the status to `ready-for-agent` once all external blockers are done. The tracker checks local blockers separately.

**Status:** ready-for-agent

- [ ] Split each valid multibyte fixture at every possible byte boundary and compare the decoded scalar sequence.
- [ ] Reject an invalid continuation and a truncated final sequence with the original offset and no full payload in diagnostics.
