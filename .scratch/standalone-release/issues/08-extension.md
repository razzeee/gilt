# 08: Reject legacy source paths

**What to build:** Audit all tracked source mappings and enforce `.gilt` in both compiler paths, including manifests, discovery and explicit file commands. Align contributor and user guidance.
**Requirements:** REQ-paths, REQ-reject, REQ-history
**Blocked by:** 01: Rename maintained programs; 02: Rename bootstrap inputs; 03: Resolve historical evidence; 04: Migrate external consumers
**Status:** ready-for-agent

- [ ] Compare the complete tracked inventory to the original revision. Confirm no tracked legacy source remains and migrated programs retain their verification scope.
- [ ] Exercise explicit, legacy-only and mixed discovery with a failing `.proof` program. Require nonzero status, the path and rename advice in human and supported structured output before any partial success.
- [ ] Check `verify.proof`, historical reads and `.gilt` projects still work. Remove dual-extension guidance and offer no migration command.
