# 46: Check labels after installation

**What to build:** Run and prove the same slice policy with the installed compiler. Confirm precise errors for malformed literals and unsafe bounds.

**Requirements:** REQ-standalone, REQ-string-type, REQ-string-proof

**Blocked by:** 42: Prove a guarded label slice

**Status:** ready-for-agent

- [ ] The installed stage proves and executes the reviewed slice example on empty and multibyte labels.
- [ ] An invalid escape reports the original span. Removing the slice guard yields a replayable out-of-bounds case.
