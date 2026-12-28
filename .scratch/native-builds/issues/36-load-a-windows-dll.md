# 36: Load a Windows DLL

**What to build:** Generate a DLL, C header and import library for x86-64. Link a client and verify successful calls and recoverable errors.

**Blocked by:** 27: Reject invalid foreign calls safely; 34: Run a Windows x86-64 executable

**Status:** done

- [x] An independent Windows client links the import library using the generated header and loads the DLL.
- [x] A bad call returns an error and a later valid call succeeds.

[Native Windows execution](https://github.com/razzeee/gilt/actions/runs/51984928057) passed on `8b5a5d0` using an MSVC client and the LLVM-built DLL.
