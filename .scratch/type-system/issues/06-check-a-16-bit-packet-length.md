# 06: Check a 16-bit packet length

**What to build:** Run pure u16 and uint16 functions and enumerate exactly 65,536 inputs. Reject a larger product before filtering and preserve old literal inference.

**Requirements:** REQ-unsigned, REQ-literals, REQ-exhaustive, REQ-diagnostics

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] One u16 parameter yields 65,536 assignments. A second Boolean exceeds the limit even with a restrictive precondition.
- [ ] Accept 65535 and reject 65536 in u16 executable context, including unreachable branches. Unconstrained existing literals still default to u8.
