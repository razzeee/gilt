# 16: Run decreasing calls with new widths

**What to build:** Prove a new unsigned measure, execute simultaneous signed updates and retain the runtime decrease guard. Reject signed measures.

**Requirements:** REQ-recursion, REQ-symbolic

**Blocked by:** 08: Support 32-bit unsigned fields; 12: Extend signed range checks

**Status:** ready-for-agent

- [ ] Prove an unsigned measure and compare simultaneous signed updates against the old argument values.
- [ ] Reject signed measures and nondecreasing recursion. Keep the executable decrease guard.
