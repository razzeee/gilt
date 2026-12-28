# 37: Load a macOS dynamic library

**What to build:** Export the scalar C ABI in an ARM64 dylib. Verify symbol visibility and error recovery in a macOS host.

**Blocked by:** 27: Reject invalid foreign calls safely; 32: Run a macOS ARM64 executable

**Status:** done

- [x] A macOS ARM64 host resolves the documented public symbols and calls the dylib.
- [x] The host recovers from an invalid argument and returns the next valid result.

[Native Apple silicon execution](https://github.com/razzeee/gilt/actions/runs/51989617200) passed on `73f6dd4`, including signature verification, export checks and recovery.
