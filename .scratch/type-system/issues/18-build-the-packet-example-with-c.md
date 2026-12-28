# 18: Build the packet example with C

**What to build:** Run the proved length policy through the native interface. Check decimal ranges, clean EOF, malformed records and preservation of prior artifacts on failure.

**Requirements:** REQ-native, REQ-capabilities

**Blocked by:** 13: Narrow a packet length safely

**Status:** ready-for-agent

- [ ] Compare packet replies at 0, 255, 256 and 65535 with independent answers.
- [ ] Distinguish clean EOF from a malformed record after a valid one. A failed multi-target build preserves prior outputs.
