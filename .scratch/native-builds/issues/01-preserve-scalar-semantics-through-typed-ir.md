# 01: Preserve scalar semantics through typed IR

**What to build:** Route one verified byte function through the typed representation into the existing C backend. Compare all 256 results and source diagnostics with the interpreter.

**Blocked by:** None (can start immediately)

**Status:** done

- [x] All 256 byte inputs match the interpreter.
- [x] A faulty implementation fails against the unchanged contract and identifies the failing expression.
