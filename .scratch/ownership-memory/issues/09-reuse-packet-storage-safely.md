# 09: Reuse packet storage safely

**What to build:** Read a selected header and reuse its buffer. Reject growth with a live view even when capacity suffices. Retry after failure and detect leaks or double release.

**Requirements:** REQ-owner, REQ-storage, REQ-failure, REQ-proof

**Blocked by:** 04: Check overlapping selected views; 07: Move a buffer between bindings; 08: Grow and truncate without losing data

**Status:** ready-for-agent

- [ ] Select either header, read it and reuse the storage after last use. Compare replies with an independent copying reader.
- [ ] Refuse invalidating growth during a live view even with spare capacity. Check allocation and release counts across refusal, retry and early exit.
