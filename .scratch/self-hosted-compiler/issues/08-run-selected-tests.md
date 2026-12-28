# 08: Run selected tests

**What to build:** Let developers list, select and retry project examples without dropping trusted tests.

**Requirements:** REQ-driver, REQ-trust, REQ-cli

**Blocked by:** 07: Check a new project

**Status:** done

- [x] Exercise listing, exact names and filters with passing and failing examples.
- [x] Give a trusted test and candidate test the same name. Confirm filters cannot suppress trusted cases and retry selects the right failures.
- [x] Compare summaries and status before and after repair, including an interrupted test run.
