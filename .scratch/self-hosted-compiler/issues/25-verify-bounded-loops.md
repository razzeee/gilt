# 25: Verify bounded loops

**What to build:** Let users check loop safety and termination before running a program.

**Requirements:** REQ-runtime

**Blocked by:** 24: Verify assignments

**Status:** done

- [x] Prove and execute a bounded array loop at its supported boundaries.
- [x] Break the invariant, bounds and decreasing measure separately. Require a precise failure or incomplete result and no published verified binary.
- [x] Confirm the repair with the original baseline and check that runtime guards remain active.
