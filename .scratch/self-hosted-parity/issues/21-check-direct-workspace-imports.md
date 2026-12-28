# 21: Check direct workspace imports

**What to build:** Expose only direct signatures and reject invalid dependencies through the workspace protocol.

**Requirements:** REQ-imports

**Blocked by:** None (can start immediately)

**Status:** done

- [x] Keep edition 1 programs independent.
- [x] Compare a direct import with access through an intermediary. Only the direct signature is visible.
