# 05: Automatically bump package versions

**What to build:** Apply the minimum version reported by the comparison through `gilt package bump`.
**Requirements:** REQ-bump, REQ-rank, REQ-uncertain
**Blocked by:** 04: Detect behavioral compatibility changes
**Status:** ready-for-agent

- [ ] Check the first release and each bump level, including resets of lower components.
- [ ] Compare project bytes to confirm only the package version changes and repeated runs do not increment twice.
- [ ] Leave files untouched on unchanged content, invalid candidates, incomplete comparisons and write failures.
