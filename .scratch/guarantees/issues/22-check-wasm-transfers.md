# 22: Check the Wasm transfer

**What to build:** Check the transfer result returned to a Wasm host, including field order and full-width balances.

**Requirements:** REQ-portability, REQ-executable

**Blocked by:** 13: Report what a build checked; 17: Prove transfer outcomes

**External blocker:** data-types-collections 09: Exchange nested values on the web (resolved in 1531fd3)

**Status:** ready-for-agent

- [ ] Compare both compilers where supported with independent ordinary, rejected and full-width outcomes. Identify the module, entry point and tested domain.
- [ ] Detect exchanged fields with unequal balances and an incorrect acceptance flag. Reject unsupported layouts explicitly. Keep sampled results separate from proof.
