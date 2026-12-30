# 04: Transfer file-backed buffers efficiently

**What to build:** A caller can replay a large sealed memory file through Linux sendfile or the buffered fallback using the same range operation.

**Blocked by:** 03: Replay buffers over TCP

**Status:** done

**Requirements:** REQ-transfer, REQ-replay, REQ-life

- [x] Force each transfer path and compare independent receiver bytes, offsets and deadlines across multiple passes.
- [x] Test unsupported fast transfers, partial progress and peer closure. Never duplicate a prefix or conceal a transport error during fallback.
- [x] Verify buffered appends, bounded fallback memory and cleanup after allocation, write and seal failures. A failed seal prevents replay.
