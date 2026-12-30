# 01: Reproduce the checkout failure

**What to build:** Let readers run the broken checkout example in the current tutorial, identify the failing order and verify the repair.

**Blocked by:** None

**Status:** ready-for-agent

**Requirements:** REQ-start, REQ-proof, REQ-cli-check

- [ ] Identify the compiler and prerequisites. Check setup with gilt and Z3 and provide a way to skip installation.
- [ ] Start with a complete .gilt example that promises free shipping at $50 but excludes exactly $50. Keep the existing section bookmarks usable.
- [ ] Run the documented steps in a clean directory. Confirm the $60 sample passes and the proof reports $50. Show the expected output and exit status for each command.
- [ ] Repair only the body, prove the rule for every unsigned 64-bit total and add an independent $50 test. Confirm both tests pass.
- [ ] Explain why a timeout or unknown result leaves the proof incomplete. Link the first contract explanation to the contracts guide.
