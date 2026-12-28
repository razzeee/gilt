# 12: Replay a scheduling trace

**What to build:** Record logical IDs, wakeups, terminal choices and deadlines without payloads. Replay with a scripted clock, locate the first divergent event and flag truncated traces.

**Requirements:** REQ-replay

**Blocked by:** 03: Propagate deadlines through a scope

**Status:** ready-for-agent

- [ ] Replay recorded logical choices, deadlines, wakeups and terminal outcomes with a controlled clock and no recorded payloads.
- [ ] Change one event to locate the first divergence. A trace reaching the storage limit is marked incomplete.
