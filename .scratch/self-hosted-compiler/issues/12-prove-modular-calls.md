# 12: Prove modular calls

**What to build:** Let users recheck a caller after an edit while preserving the original callee guarantees.

**Requirements:** REQ-proof

**Blocked by:** 11: Prove a single file

**Status:** ready-for-agent

- [ ] Prove a caller against a sufficient contract and detect a weakened guarantee independently of the current callee body.
- [ ] Distinguish an insufficient contract from a concrete violation. Block callers when a callee proof is incomplete.
- [ ] Compare the edited result with a clean modular proof using the same baseline.
