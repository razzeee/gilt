# 27: Recover editor diagnostics

**What to build:** Let an editor launch the installed gilt language server and follow live edits.

**Requirements:** REQ-editor, REQ-language

**Blocked by:** 05: Run samples from gilt

**Status:** ready-for-agent

- [ ] Initialize over the public protocol without the Rust compiler. Open a file and receive diagnostics for incomplete input.
- [ ] Repair the document and verify stale diagnostics disappear. Compare the result with a fresh session.
- [ ] Exercise fragmented messages and shutdown without losing replies or leaving child processes.
