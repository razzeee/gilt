# 35: Run a Windows ARM64 executable

**What to build:** Combine ARM64 code generation with Windows PE output. Report cross-build evidence separately until a compatible runner executes the program.

**Blocked by:** 31: Run a Linux ARM64 executable; 34: Run a Windows x86-64 executable

**Status:** done

- [x] The PE image identifies ARM64 and a compatible runner checks scalar output when available.
- [x] A cross-build alone is recorded as unexecuted.

[Native Windows ARM64 execution](https://github.com/razzeee/gilt/actions/runs/51983924126) passed on `f7e6d0f`.
