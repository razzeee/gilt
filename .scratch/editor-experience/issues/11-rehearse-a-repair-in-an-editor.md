# 11: Rehearse a repair in an editor

**What to build:** Document capabilities and fallbacks.

**Requirements:** REQ-integration

**Blocked by:** 02: Navigate parameters and match bindings; 09: Invalidate project proof results; 10: Replay editor diagnostics

**Status:** done

- [x] Navigate, repair and recheck in one real client. Capture evidence and measure startup, edit latency and retained memory.
- [x] Repeat navigation with the solver missing and check that the client labels verification as unavailable.

**Checks:** Reviewed the documentation in `dcfd346` and five Neovim 0.11.5 screenshots. Navigation reached `x: u8` with and without Z3. The unsaved change failed for `x = 7` at version 7. The repair proved against the project contract at version 8. Without Z3 the client reported `verification unavailable`. The implementer reported that saved CLI verification passed.

**Measurements:** The `gilt init repair` starter ran on a warm debug build before the workspace rename merge. Initialization took 9.47 ms and first diagnostics arrived at 11.13 ms. With debounce disabled, 100 edits took a median 0.135 ms and a 95th percentile of 0.209 ms to publish diagnostics. Server RSS rose from 8,796 to 9,284 KiB after proofs and edits.
