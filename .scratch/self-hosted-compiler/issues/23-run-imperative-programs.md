# 23: Run imperative programs

**What to build:** Let users compile and execute ordinary imperative programs through either bootstrap backend.

**Requirements:** REQ-runtime, REQ-driver, REQ-language

**Blocked by:** 05: Run samples from gilt

**Status:** ready-for-agent

- [ ] Compile the same supported program via C and direct routes. Compare outputs and runtime bounds failures with independent expectations.
- [ ] Check resource limits, missing inputs and unsupported constructs. Report the failing location when available.
- [ ] Confirm the evidence distinguishes runtime checks from source verification.
