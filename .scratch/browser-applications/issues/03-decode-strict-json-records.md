# 03: Decode strict JSON records

**What to build:** Read strings, booleans and bounded integers.

**Requirements:** REQ-records

**Blocked by:** 01: Round-trip browser text

**Status:** ready-for-agent

- [ ] Reject duplicate, unknown and missing keys and preserve canonical full-width decimal identifiers.
- [ ] Test escaped duplicate keys, the maximum u64 and one above it. Failed decoding must leave state unchanged.
