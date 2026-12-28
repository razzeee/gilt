# 18: Verify a compiler fixed point

**What to build:** Rebuild twice without external native tools, Rust or Python. Compare stages, prove the scanner rules and reject a stale seed or table. Keep the independent C bootstrap.

**Blocked by:** 17: Rebuild a complete direct stage

**Status:** done

- [x] Two successive direct rebuilds produce identical stages without Rust, Python or external native build tools.
- [x] The scanner proof succeeds and stale inputs fail. The C seed route still passes.
