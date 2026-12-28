# 42: Prove a guarded label slice

**What to build:** Check scalar and byte limits, concrete admission and safe bounds. Replay a bad label, reject a changed unit under review and report unsupported content reasoning.

**Requirements:** REQ-string-proof, REQ-extended-scope, REQ-review, REQ-reuse

**Blocked by:** 41: Join and slice labels

**Status:** ready-for-agent

- [ ] Prove bounds for an admitted guarded slice. A removed guard produces a replayable label and exact failing range.
- [ ] Reject a protected unit change and compare clean and reused proofs. Unsupported content reasoning remains explicit and proof makes no memory availability claim.
