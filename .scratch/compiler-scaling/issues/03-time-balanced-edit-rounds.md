# 03: Time balanced edit rounds

**What to build:** Isolate cache roots, warm-ups and timed environments.

**Requirements:** REQ-timing

**Blocked by:** 02: Compare project edits with clean builds

**Status:** done

- [x] Match CPU and wall samples with separate phase and reuse profiles.
- [x] Set inherited profiling options and confirm that no timed sample records profiling work.

The implementer reported that Split commit `c3abee835f346922cc5c0ba41f1f15bd54da45c9` passed 16 focused tests and the four-language smoke run. The merge check repeated three tests for rotation, environment isolation and parity timeout.
