# 03: Resolve historical evidence

**What to build:** Rename archived source copies and fixtures. Update evidence readers and writers and document the old path to new path mapping.
**Requirements:** REQ-paths, REQ-history
**Blocked by:** None
**Status:** ready-for-agent

- [ ] Replay a bound `source.proof` record against the original digest. Compare recorded values and frozen files byte for byte. Round-trip a new `source.gilt` record.
- [ ] Reject ambiguous copies, changed bytes and missing mappings. Keep the legacy lookup confined to historical records.
