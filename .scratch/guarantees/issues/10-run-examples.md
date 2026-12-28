# 10: Run examples at either scope

**What to build:** Run selected examples for one file or a project and show exactly which examples contributed to the result.

**Requirements:** REQ-scope, REQ-migration, REQ-evidence

**Blocked by:** 09: Select consistent type checks

**Status:** done

- [x] Show separate counts and failures for source and independent examples. A file result must not claim project coverage.
- [x] Match exit status and failure details across human, JSON and supported JSONL output. Show how to retain legacy enumeration plus tests.
