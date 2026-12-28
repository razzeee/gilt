# 45: Exchange labels with Wasm

**What to build:** Validate guest memory ranges and UTF-8 before decoding. Keep returned text alive until release and reject invalid pointers and lengths.

**Requirements:** REQ-string-targets, REQ-string-storage

**Blocked by:** 42: Prove a guarded label slice

**Status:** ready-for-agent

- [ ] Round-trip an owned UTF-8 result and release it after its source buffer is gone.
- [ ] Reject out-of-bounds or overflowing memory ranges and invalid UTF-8 without changing previously returned data.
