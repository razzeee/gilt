# 01: Accept integer aliases

**What to build:** Check and format byte, uint8 and uint64 against unchanged reviews. Keep bool as the sole Boolean spelling and allow boolean as an identifier.

**Requirements:** REQ-spellings, REQ-context, REQ-format, REQ-review

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] Formatting twice produces identical short spellings without changing comments or identifiers.
- [ ] Both source extensions reject boolean as a type while accepting it as a function or parameter name.
