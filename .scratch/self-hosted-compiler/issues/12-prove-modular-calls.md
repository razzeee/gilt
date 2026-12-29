# 12: Prove modular calls

**What to build:** Let users recheck a caller after an edit while preserving the original callee guarantees.

**Requirements:** REQ-proof

**Blocked by:** 11: Prove a single file

**Status:** done

- [x] Prove a caller against a sufficient contract and detect a weakened guarantee independently of the current callee body.
- [x] Distinguish an insufficient contract from a concrete violation. Block callers when a callee proof is incomplete.
- [x] Compare the edited result with a clean modular proof using the same baseline.
