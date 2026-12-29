# 10: Run exhaustive file tests

**What to build:** Let a user select file tests and see which input exposed a failure.

**Requirements:** REQ-domain, REQ-cli

**Blocked by:** 09: Check every finite input

**Status:** done

- [x] Run the whole file and a supported selection with equivalent .proof and .gilt inputs.
- [x] Compare failing inputs, source spans, status and coverage in text, JSON and supported streams. Distinguish named examples from exhaustive tests.
- [x] Verify an unsupported domain cannot produce a passing exhaustive summary.
