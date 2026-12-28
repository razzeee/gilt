# 44: Exchange labels with JavaScript

**What to build:** Reject unpaired surrogates. Match browser scalar indexing and preserve embedded zeroes and literal text in both directions.

**Requirements:** REQ-string-targets, REQ-string-operations

**Blocked by:** 42: Prove a guarded label slice

**Status:** ready-for-agent

- [ ] An independent host round-trips supplementary characters, combining marks, markup-like text and embedded zeroes.
- [ ] Reject lone surrogates and check slices by Unicode scalar even when UTF-16 offsets differ.
