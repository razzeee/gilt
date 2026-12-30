# 05: Automatically bump package versions

**What to build:** Apply the minimum version reported by the comparison through `gilt package bump`.
**Requirements:** REQ-bump, REQ-rank, REQ-uncertain
**Blocked by:** 04: Detect behavioral compatibility changes
**Status:** done

- [x] Check the first release and each bump level, including resets of lower components.
- [x] Compare project bytes to confirm only the package version changes and repeated runs do not increment twice.
- [x] Leave files untouched on unchanged content, invalid candidates, incomplete comparisons and write failures.
