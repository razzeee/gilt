# 29: Rebuild the relocated stage twice

**What to build:** Compare complete direct stages, modes and scanner data.

**Requirements:** REQ-bootstrap

**Blocked by:** 28: Relocate an installed compiler

**Status:** done

- [x] Repeat independent scanner checks and confirm the C seed still works.
- [x] Compare regenerated scanner data with independent rule enumeration and reject stale trusted inputs.
