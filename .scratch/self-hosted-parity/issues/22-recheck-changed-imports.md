# 22: Recheck changed imports

**What to build:** Recheck changed imports.

**Requirements:** REQ-imports

**Blocked by:** 21: Check direct workspace imports

**Status:** done

- [x] Compare notification results with clean checks after body, signature and dependency edits and restoration.
- [x] Remove and restore an import. Compare affected diagnostics and rechecked modules with a fresh workspace.

The installed C and twice-rebuilt direct stages passed the workspace tests
against production. An open session reports a removed file and blocks its
callers. A fresh session rejects the missing file before its first reply.
Restart after manifest changes. Both storage preflights blocked the full
suite and Split smoke run.
