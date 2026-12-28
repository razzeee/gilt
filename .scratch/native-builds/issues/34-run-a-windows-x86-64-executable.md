# 34: Run a Windows x86-64 executable

**What to build:** Produce a PE executable with Windows calling conventions and console I/O. Verify a full-width scalar result and invalid input on Windows.

**Blocked by:** 05: Run a direct Linux x86-64 executable

**Status:** done

- [x] Windows loads the x86-64 PE executable and preserves maximum-width console values.
- [x] Malformed input returns a failing exit status.

[Native Windows execution](https://github.com/razzeee/gilt/actions/runs/51980562082) passed on `eccd77a`.
