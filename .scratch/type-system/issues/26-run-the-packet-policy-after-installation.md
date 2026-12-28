# 26: Run the packet policy after installation

**What to build:** Check, prove and build a scalar guarded packet conversion with the installed compiler. Replay the bad conversion and compare against independent answers.

**Requirements:** REQ-standalone, REQ-unsigned

**Blocked by:** 04: Read aliases in the installed compiler; 13: Narrow a packet length safely

**Status:** ready-for-agent

- [ ] The installed stage checks, proves and directly builds a guarded scalar length conversion under its reviewed contract.
- [ ] Compare boundary outputs with fixed answers and replay the first bad narrowing after removing the guard.
