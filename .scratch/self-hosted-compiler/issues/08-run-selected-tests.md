# 08: Run selected tests

**What to build:** Let developers list, select and retry project examples without dropping trusted tests.

**Requirements:** REQ-driver, REQ-trust, REQ-cli

**Blocked by:** 07: Check a new project

**Status:** ready-for-agent

- [ ] Exercise listing, exact names and filters with passing and failing examples.
- [ ] Give a trusted test and candidate test the same name. Confirm filters cannot suppress trusted cases and retry selects the right failures.
- [ ] Compare summaries and status before and after repair, including an interrupted test run.
