# 06: Replace reports after successful writes

**What to build:** Exercise create and replacement modes with short writes, flush and close failures. Preserve the previous report before commit and distinguish uncertain durability.

**Requirements:** REQ-files, REQ-errors

**Blocked by:** 05: Read a bounded configuration file

**Status:** ready-for-agent

- [ ] Exercise new-file creation and replacement beside an existing report. Verify exact bytes with an independent reader.
- [ ] Inject short writes and flush and close failures. Preserve the old report before commit and identify uncertain postcommit durability separately.
