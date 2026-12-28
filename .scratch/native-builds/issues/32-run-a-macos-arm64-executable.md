# 32: Run a macOS ARM64 executable

**What to build:** Reuse ARM64 instruction generation to produce Mach-O output. Exercise the platform loader on macOS and diagnose missing platform prerequisites.

**Blocked by:** 31: Run a Linux ARM64 executable

**Status:** done

- [x] The macOS loader runs the ARM64 Mach-O executable and produces correct output.
- [x] Missing platform prerequisites produce a specific diagnostic.

[Apple silicon execution](https://github.com/razzeee/gilt/actions/runs/51984537851) passed on `c490aff`, including strict signature verification, all 256 byte inputs and six invalid inputs.
