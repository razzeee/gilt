# 01: End a borrow after its last read

**What to build:** Allow an owner write after the last straight-line use. Reject the same write before a later read and show all three source locations.

**Requirements:** REQ-live, REQ-access, REQ-diagnostics

**Blocked by:** None (can start immediately)

**Status:** done

- [x] A write after the final read succeeds and produces the expected bytes.
- [x] Move the write before a later read. The diagnostic identifies the borrow, write and later read.

The original check covered both extensions. Repeat it with the migrated `.gilt` fixture.
