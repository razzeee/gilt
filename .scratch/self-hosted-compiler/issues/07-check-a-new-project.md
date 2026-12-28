# 07: Check a new project

**What to build:** Let users initialize a project and check it from a nested directory.

**Requirements:** REQ-driver, REQ-cli

**Blocked by:** 05: Run samples from gilt

**Status:** ready-for-agent

- [ ] Create a project, discover its manifest and check both source extensions. Respect the repository boundary and explicit file selection.
- [ ] Introduce a type error and compare its span, status and supported human, JSON and JSONL results, including the final summary.
- [ ] Repair the source and verify the error disappears.
