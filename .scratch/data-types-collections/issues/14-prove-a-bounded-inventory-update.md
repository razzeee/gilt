# 14: Prove a bounded inventory update

**What to build:** Compare read-only lookup and one adjustment with a functional model. State item bounds and admission. Replay a counterexample without claiming allocator correctness.

**Requirements:** REQ-proof, REQ-review

**Blocked by:** 04: Prove a relation between item fields; 11: Index inventory by integer key

**Status:** ready-for-agent

- [ ] Establish admission and bounds for read-only lookup and one update against an independent functional model.
- [ ] Change the wrong item and replay the failing state. Report the checked bounds and leave allocator behavior outside the proof.
