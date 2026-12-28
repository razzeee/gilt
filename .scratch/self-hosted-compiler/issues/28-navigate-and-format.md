# 28: Navigate and format

**What to build:** Let users navigate and format a document using its current unsaved contents.

**Requirements:** REQ-editor

**Blocked by:** 27: Recover editor diagnostics; 06: Format a file

**Status:** ready-for-agent

- [ ] Check hover, symbols and navigation after moving a declaration. Compare returned ranges with the current document.
- [ ] Apply formatting edits and compare the result with command-line formatting.
- [ ] Exercise an incomplete edit and repair without returning stale locations or corrupting the buffer.
