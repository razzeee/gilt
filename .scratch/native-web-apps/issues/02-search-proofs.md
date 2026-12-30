# 02: Prove search decisions

**What to build:** Let reviewers replay search histories and prove when a request can start and which completion can publish under an independent contract baseline.

**Requirements:** REQ-order, REQ-proof

**Blocked by:** None

**Status:** ready-for-agent

- [ ] Prove that accepted starts advance the epoch and activate the new ticket. At the maximum epoch preserve state and issue no work.
- [ ] Prove that cancellation deactivates the ticket and only its first active matching completion can publish or end loading. Replay reverse, canceled and duplicate replies, including errors.
- [ ] Reject a faulty transition and a weakened contract separately under unchanged trusted inputs. Report an unresolved obligation or timeout as incomplete.
