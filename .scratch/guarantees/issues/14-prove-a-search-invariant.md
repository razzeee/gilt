# 14: Prove a search invariant

**What to build:** Prove that a scalar search policy starts in a valid state and preserves its invariant on every admitted step.

**Requirements:** REQ-state, REQ-evidence

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] Check that initial states exist and all satisfy the invariant. Check safety, definedness and preservation for every invariant state and admitted event.
- [ ] Fail empty initial or global step domains while accepting individual terminal states. Distinguish a bad initial state from a faulty step.
- [ ] Demonstrate why a failing induction step might be unreachable. Keep it distinct from a replayed history and report incomplete proofs.
