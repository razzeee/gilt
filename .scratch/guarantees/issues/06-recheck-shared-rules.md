# 06: Recheck edits to shared rules

**What to build:** Ensure a reviewer sees the same decision after an edit as after a fresh verification.

**Requirements:** REQ-trust

**Blocked by:** 05: Share a reviewed eligibility rule

**Status:** ready-for-agent

- [ ] Warm the cache, change an indirect helper or trusted revision and check review inputs before reusing a result. Compare outcomes, locations and diagnostics with a clean run.
- [ ] Repair the helper and repeat with an unrelated body edit. Document which checks reran, elapsed time and memory for cold and repeated runs.
