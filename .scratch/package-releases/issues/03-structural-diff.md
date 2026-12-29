# 03: Detect structural API changes

**What to build:** Let maintainers preview structural changes with a read-only `gilt package diff`.
**Requirements:** REQ-shape, REQ-diff, REQ-rank
**Blocked by:** 02: Capture immutable release baselines
**Status:** ready-for-agent

- [ ] Classify independent exports as minor and removals, renames, incompatible signatures, layout breaks and changes that break exhaustive callers as major.
- [ ] Show the baseline, all changed symbols, locations, reasons and highest required bump in human output and versioned JSON.
- [ ] Check identical content, private edits and mixed changes. Return success for a completed major comparison and a nonzero status for errors or unsupported comparisons.
- [ ] Leave comparisons that need unavailable behavioral checks incomplete. Verify the command writes nothing.
