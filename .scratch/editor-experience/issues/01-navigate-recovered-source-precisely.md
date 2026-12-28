# 01: Navigate recovered source precisely

**What to build:** Jump to existing functions after malformed declarations, CRLF and multibyte edits using negotiated offsets.

**Requirements:** REQ-ranges

**Blocked by:** None (can start immediately)

**Status:** done

- [x] Exclude synthetic symbols.
- [x] Compare UTF-16 and supported alternative ranges after a supplementary character and a malformed declaration.

**Checks:** All three navigation tests and three recovery tests passed on rerun with the existing release test binaries. The tests check UTF-8, UTF-16 and UTF-32 ranges after a mixed-line-ending edit, exclude the malformed function and a commented declaration, and reject rename. `cargo fmt --check` and `git diff --check` passed. The implementer reported that smoke passed for `07d17ec`.
