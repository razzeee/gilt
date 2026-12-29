# 16: Check an edition 1 project

**What to build:** Discover the nearest eligible manifest, check selected `.gilt` sources independently and report scope and status.

**Requirements:** REQ-project, REQ-commands, REQ-reports

**Blocked by:** None (can start immediately)

**Status:** done

- [x] Retain legacy single-file command semantics.
- [x] Start inside a nested directory. Verify that an unrelated sibling source cannot provide a missing definition.

The original check allowed both extensions. The [source migration](../../standalone-release/spec.md)
requires explicit rejection of legacy paths even in mixed projects.
