# 09: Select consistent type checks

**What to build:** Give users explicit version selection for type checking a file or project and a named way to request exhaustive checking.

**Requirements:** REQ-scope, REQ-migration, REQ-evidence

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] Show the same type error at both scopes. Identify selected sources in human, JSON and supported JSONL output.
- [ ] Preserve legacy file enumeration, existing .proof inputs and baselines. Document how to request the same exhaustive check explicitly.
- [ ] Reject unknown versions, unsupported combinations and domains above the enumeration limit without silently changing checks.
