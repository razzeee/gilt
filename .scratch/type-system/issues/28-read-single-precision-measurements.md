# 28: Read single-precision measurements

**What to build:** Round decimal and exponent literals directly to f32, format float32 consistently and run typed calls. Reject ambiguous literals and exhaustive claims.

**Requirements:** REQ-float-types, REQ-format, REQ-context, REQ-extended-scope

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] Decimal and exponent fixtures round directly to binary32, including a halfway case. Formatting preserves existing identifiers.
- [ ] Reject ambiguous precision and overflowing finite literals. A full-domain exhaustive request remains incomplete.
