# 07: Check a local CSV comparison

**What to build:** Check a local CSV comparison.

**Requirements:** REQ-csv

**Blocked by:** None (can start immediately)

**Status:** done

- [x] Compare every decoded field and rejection case before timing matching parsers on quoted and multiline data.
- [x] Drop one quoted field while preserving row count. The comparison must fail before timing.
