# 04: Rename pure local symbols

**What to build:** Preview versioned edits.

**Requirements:** REQ-rename

**Blocked by:** 02: Navigate parameters and match bindings

**Status:** done

- [x] Reject capture and invalid names while preserving unrelated text and protected inputs.
- [x] Apply the proposed edits to a disposable file and recheck it. Keep comments, strings and reviewed files unchanged.

**Checks:** The reported run for `3e95de5` passed 14 navigation tests, nine verification tests, formatting, focused Clippy and smoke. The rename test applied version 7 edits to a temporary file and passed `gilt check`. It preserved CRLF, quoted text in a comment, a second function and both reviewed files. Separate tests covered match arms, capture and invalid names.
