# 25: Verify bounded loops

**What to build:** Let users check loop safety and termination before running a program.

**Requirements:** REQ-runtime

**Blocked by:** 24: Verify assignments

**Status:** ready-for-agent

- [ ] Prove and execute a bounded array loop at its supported boundaries.
- [ ] Break the invariant, bounds and decreasing measure separately. Require a precise failure or incomplete result and no published verified binary.
- [ ] Confirm the repair with the original baseline and check that runtime guards remain active.
