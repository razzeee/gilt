# 07: Use a controllable monotonic deadline

**What to build:** Separate wall timestamps and elapsed time. Check duration overflow and pass explicit logical time to a policy. Moving wall time backwards cannot extend the deadline.

**Requirements:** REQ-time

**Blocked by:** 01: Import a versioned output service

**Status:** ready-for-agent

- [ ] Use scripted wall and monotonic clocks to check units, resolution, checked duration arithmetic and logical time passed to a pure policy.
- [ ] A backward wall-clock adjustment never extends a deadline. An overflowing duration is rejected before use.
