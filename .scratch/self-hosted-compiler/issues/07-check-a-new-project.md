# 07: Check a new project

**What to build:** Let users initialize a project and check it from a nested directory.

**Requirements:** REQ-driver, REQ-cli

**Blocked by:** 05: Run samples from gilt

**Status:** done

- [x] Create a project, discover its manifest and check `.gilt` files. Respect the repository boundary and explicit file selection.
- [x] Introduce a type error and compare its span, status and supported human, JSON and JSONL results, including the final summary.
- [x] Repair the source and verify the error disappears.

The original check covered both extensions. The [trial](../../standalone-release/spec.md)
must reject mixed projects explicitly during discovery.
