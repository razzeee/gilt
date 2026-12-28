# 19: Build signed native calculations

**What to build:** Check signed ranges and conversions before host operations. Exercise minimum division, remainder and sign extension in executable and library calls.

**Requirements:** REQ-native, REQ-arithmetic

**Blocked by:** 14: Convert across integer signs and widths; 18: Build the packet example with C

**Status:** ready-for-agent

- [ ] Executable and library calls agree on negative arguments, sign extension and safe conversions.
- [ ] Check division and remainder at the signed minimum without undefined host arithmetic. Reject invalid decimal inputs before narrowing.
