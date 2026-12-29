# 03: Resolve historical evidence

**What to build:** Rename archived source copies and fixtures. Update evidence readers and writers and document the old path to new path mapping.
**Requirements:** REQ-paths, REQ-history
**Blocked by:** None
**Status:** in-progress

- [ ] Replay a bound `source.proof` record against the original digest. Compare recorded values and frozen files byte for byte. Round-trip a new `source.gilt` record.
- [x] Reject ambiguous copies, changed bytes and missing mappings. Keep the legacy lookup confined to historical records.

`96b1a41c` includes `d8fb1a22` and `4b95b148`. All 18 renamed sources
matched their original hashes at `c5db3668`. The 53 preserved files matched
byte for byte. Replay passed all 20 solver queries. The historical audit
checks for ambiguous copies, changed bytes and unmapped paths. It rejected
all four altered embedded sources.

The Rust round-trip for a new `source.gilt` record remains open.
