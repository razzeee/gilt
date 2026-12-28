# 13: Explore bounded search schedules

**What to build:** Compare small two-child channel schedules with an independent transition model. Replay a faulty publication trace and mark exhausted step or queue budgets incomplete.

**Requirements:** REQ-assurance, REQ-replay

**Blocked by:** 11: Join two scripted search sources; 12: Replay a scheduling trace; 06: Send owned values through a bounded channel

**Status:** ready-for-agent

- [ ] Enumerate the two-child scenario within documented queue, step and scheduling limits and compare outcomes with an independent model.
- [ ] Replay a faulty publication trace. Exhausted exploration budgets remain incomplete and never certify unexamined schedules.
