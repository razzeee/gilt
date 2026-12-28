# 05: Read a bounded configuration file

**What to build:** Open a caller-selected file in a scoped mode. Distinguish missing files, denied access and size limits. Release handles after partial reads and early returns.

**Requirements:** REQ-files, REQ-limits

**Blocked by:** 03: Report partial byte transfers

**Status:** ready-for-agent

- [ ] Read empty and exact-limit files from a caller-selected location. Distinguish missing, denied and oversized inputs.
- [ ] Force a partial read and early return. Independent handle counts return to the initial level.
