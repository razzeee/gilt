# 06: Compare equal work across backends

**What to build:** Run scalar, transfer and graph cases on C, direct, LLVM and supported installed stages.

**Requirements:** REQ-backends

**Blocked by:** 03: Time balanced edit rounds

**Status:** done

- [x] Separate startup from steady execution and retain unsupported rows.
- [x] Force an unsupported backend case and verify that it cannot rank ahead of a completed run.

Split commit `0ab035a9eecccb54270a8fd1dc074b4e4dbf4217` passed three summary tests on review. The implementer reported all four tests passing, 13 completed routes and five unsupported routes in the tiny matrix, and a passing four-language smoke run.
