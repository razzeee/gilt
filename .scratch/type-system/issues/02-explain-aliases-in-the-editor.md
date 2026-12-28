# 02: Explain aliases in the editor

**What to build:** Show canonical types, ranges and source spellings. Check navigation, formatting errors and highlighting for names that also occur as identifiers.

**Requirements:** REQ-tools, REQ-diagnostics, REQ-context

**Blocked by:** 01: Accept integer aliases

**Status:** ready-for-agent

- [ ] Hover on uint8 shows u8 and its range of 0 through 255.
- [ ] After a longer alias shifts positions, navigation and diagnostics still select the correct identifier.
