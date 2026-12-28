# 25: Exchange tagged values on the web

**What to build:** Round-trip mixed payloads through JavaScript and Wasm. Catch truncation and wrong case selection with independent consumers.

**Requirements:** REQ-web, REQ-unions

**Blocked by:** 15: Match mixed integer payloads; 22: Run exact integers in JavaScript; 23: Run exact integers in Wasm

**Status:** ready-for-agent

- [ ] Independent hosts recover the same case and full-width value from both emitted modules.
- [ ] A truncated wide value and a swapped case each fail the external check even if generated checks agree.
