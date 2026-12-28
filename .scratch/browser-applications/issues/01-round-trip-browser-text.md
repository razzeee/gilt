# 01: Round-trip browser text

**What to build:** Build a web module that compares and concatenates scalar sequences.

**Requirements:** REQ-text, REQ-build

**Blocked by:** None (can start immediately)

**Status:** done

- [x] Preserve embedded zeroes and reject invalid surrogates or unsupported targets.
- [x] Round-trip combining marks, emoji and embedded zeroes. Reject an unpaired surrogate.
