# 51: Return labels after installation

**What to build:** Build the installed label policy and consume a returned string after releasing the input. Check malformed UTF-8 and bounded storage failure.

**Requirements:** REQ-standalone, REQ-string-storage, REQ-string-targets

**Blocked by:** 43: Return owned native strings; 46: Check labels after installation

**Status:** ready-for-agent

- [ ] An independent caller uses and releases an installed-stage label result after freeing its input.
- [ ] Malformed UTF-8 and constrained storage fail without partial text. Repeated calls leave no retained result allocations after release.
