# 11: Prove a single file

**What to build:** Let a developer prove a file against a reviewed baseline and reproduce confirmed failures.

**Requirements:** REQ-proof, REQ-driver, REQ-language

**Blocked by:** 05: Run samples from gilt

**Status:** ready-for-agent

- [ ] Check admission, safety and postconditions with independently reviewed cases. Reject a changed protected contract.
- [ ] Replay an available witness before reporting a confirmed input and point to the failing expression.
- [ ] Exercise solver timeout, unknown, missing executable and malformed output. None may produce a proof or invented witness.
