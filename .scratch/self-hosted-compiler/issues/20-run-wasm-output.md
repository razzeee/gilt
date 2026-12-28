# 20: Run Wasm output

**What to build:** Let an independent host instantiate and call a generated Wasm module.

**Requirements:** REQ-targets, REQ-driver

**Blocked by:** 11: Prove a single file

**Status:** ready-for-agent

- [ ] Exercise supported exports and boundary inputs with a host that checks reviewed expected results.
- [ ] Match production rejection behavior for unsupported signatures or contracts without silently changing target.
- [ ] Check missing tool diagnostics and distinguish skipped startup checks from passed ones.
