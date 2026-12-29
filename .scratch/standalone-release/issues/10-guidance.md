# 10: Bundle standalone guidance

**What to build:** Embed version, help and `gilt skills` in the self-hosted command. Align the guides and examples with the trial capability list.
**Requirements:** REQ-guidance, REQ-version, REQ-scope
**Blocked by:** 05: Define the compiler version; 09: Diagnose unsupported requests
**Status:** ready-for-agent

- [ ] Run all three offline after relocation without checkout, solver or development tools. Compare `--version` with `VERSION` and the reference.
- [ ] Run the documented example with declared prerequisites. Fail the consistency check on stale skills, a mismatched version or an advertised unavailable command.
