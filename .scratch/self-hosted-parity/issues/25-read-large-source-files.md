# 25: Read large source files

**What to build:** Process valid files beyond 64 KiB with few tokens.

**Requirements:** REQ-capacity

**Blocked by:** None (can start immediately)

**Status:** done

- [x] Reject truncation and controlled exhaustion before writing artifacts.
- [x] Check just below, at and above the old byte limit with a significant final token.
- [x] Stream or grow significant token text and reviewed JSON beyond 65,536 bytes. Exercise a large contract map without relying on whitespace compression.
