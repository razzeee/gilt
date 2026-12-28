# 04: Measure long-lived workspace costs

**What to build:** Track compiler, solver and process-tree peaks and retained memory after repeated notifications, restoration and idle periods.

**Requirements:** REQ-memory, REQ-edits

**Blocked by:** 02: Compare project edits with clean builds

**Status:** done

- [x] Label unavailable allocation data.
- [x] Use overlapping child lifetimes to check that separate peaks are never added as simultaneous usage.

The implementer reported that Split commit `8c4a98e6ae104c1a96f4024b7b3bf52a85f29a35` passed five tests, tiny workspace cycles and the four-language smoke run. The merge check passed three accounting tests. Two workspace tests skipped because gilt and Z3 were absent from PATH.
