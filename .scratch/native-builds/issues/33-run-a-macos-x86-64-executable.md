# 33: Run a macOS x86-64 executable

**What to build:** Combine the x86-64 emitter with Mach-O output. Run a scalar program and record translated execution separately from native execution.

**Blocked by:** 05: Run a direct Linux x86-64 executable; 32: Run a macOS ARM64 executable

**Status:** done

- [x] A macOS runner executes the x86-64 Mach-O program with correct scalar output.
- [x] Evidence distinguishes translated runs from native runs.

[Native Intel and translated Apple silicon execution](https://github.com/razzeee/gilt/actions/runs/51989617258) passed separately on `73f6dd4`.
