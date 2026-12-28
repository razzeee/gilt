# 23: Produce an optimized LLVM executable

**What to build:** Emit LLVM IR directly for a scalar function. Run the optimized result against an independent oracle and diagnose missing LLVM tools without switching backends.

**Blocked by:** 01: Preserve scalar semantics through typed IR; 02: Select a target and output kind

**Status:** done

- [x] A scalar executable built from LLVM IR passes an independent result check.
- [x] An unavailable LLVM toolchain yields a specific error without a silent fallback.
