# 20: Run integer policies through LLVM

**What to build:** Compare optimized and unoptimized scalar packet and temperature results with independent boundary vectors and validate native calling conventions.

**Requirements:** REQ-native

**Blocked by:** 14: Convert across integer signs and widths

**Status:** ready-for-agent

- [ ] Independently drive both optimization levels with signed endpoints and packet boundaries.
- [ ] Compare narrow argument extension, return values and evaluated traps through the public native interface.
