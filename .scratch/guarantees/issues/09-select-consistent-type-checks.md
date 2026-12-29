# 09: Select consistent type checks

**What to build:** Give users explicit version selection for type checking a file or project and a named way to request exhaustive checking.

**Requirements:** REQ-scope, REQ-migration, REQ-evidence

**Blocked by:** None (can start immediately)

**Status:** done

- [x] Show the same type error at both scopes. Identify selected sources in human, JSON and supported JSONL output.
- [x] Preserve legacy file enumeration and baselines. Document how to request the same exhaustive check explicitly.
- [x] Reject unknown versions, unsupported combinations and domains above the enumeration limit without silently changing checks.

The original check included `.proof` inputs. After the [source migration](../../standalone-release/spec.md),
preserve the enumeration scope on `.gilt` and reject legacy source paths in every command version.
