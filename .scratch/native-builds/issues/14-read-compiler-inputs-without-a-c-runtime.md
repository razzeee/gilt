# 14: Read compiler inputs without a C runtime

**What to build:** Run a scanner over files with argument selection, line input, byte access and text output. Compare token spans and malformed-input diagnostics.

**Blocked by:** 13: Run fixed arrays and byte output

**Status:** done

- [x] The scanner reads the selected file and reports matching spans across line boundaries.
- [x] Malformed inputs reproduce the expected diagnostics without linking a C runtime.
