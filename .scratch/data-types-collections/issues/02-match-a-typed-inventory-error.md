# 02: Match a typed inventory error

**What to build:** Run empty and payload cases through exhaustive matches. Reject missing and duplicate arms. Preserve case identity for identical payload types.

**Requirements:** REQ-enums, REQ-tooling

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] Distinguish two variants carrying the same value and evaluate only the chosen arm. Preserve existing Option and Result behavior.
- [ ] Adding a variant exposes an incomplete match. Duplicate and impossible arms identify the offending case.
