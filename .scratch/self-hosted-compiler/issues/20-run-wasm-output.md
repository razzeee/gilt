# 20: Run Wasm output

**What to build:** Let an independent host instantiate and call a generated Wasm module.

**Requirements:** REQ-targets, REQ-driver

**Blocked by:** 11: Prove a single file

**Status:** done

- [x] Exercise supported exports and boundary inputs with a host that checks reviewed expected results.
- [x] Match production rejection behavior for unsupported signatures or contracts without silently changing target.
- [x] Check missing tool diagnostics and distinguish skipped startup checks from passed ones.
