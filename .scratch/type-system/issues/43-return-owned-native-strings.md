# 43: Return owned native strings

**What to build:** Build a length-delimited UTF-8 library. Retain a result after releasing its input and verify cleanup, invalid decoding and bounded allocation failure.

**Requirements:** REQ-string-targets, REQ-string-storage

**Blocked by:** 42: Prove a guarded label slice

**Status:** ready-for-agent

- [ ] An external caller retains a length-delimited result with embedded zeroes after freeing its input and releases it repeatedly across requests.
- [ ] Malformed UTF-8 and budget exhaustion return no partial text. Check retained allocations and document native caller obligations.
