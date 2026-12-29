# 10: Run exhaustive file tests

**What to build:** Let a user select file tests and see which input exposed a failure.

**Requirements:** REQ-domain, REQ-cli

**Blocked by:** 09: Check every finite input

**Status:** done

- [x] Run the whole `.gilt` file and a supported selection.
- [x] Compare failing inputs, source spans, status and coverage in text, JSON and supported streams. Distinguish named examples from exhaustive tests.
- [x] Verify an unsupported domain cannot produce a passing exhaustive summary.

The original comparison included equivalent `.proof` inputs. The [trial](../../standalone-release/spec.md)
must reject those paths before running tests.
