# 18: Build a native library

**What to build:** Let an independent native caller use an exported function from a rebuilt library.

**Requirements:** REQ-targets

**Blocked by:** 15: Build a native executable

**Status:** ready-for-agent

- [ ] Build a supported library format and link or load it from a separate caller.
- [ ] Check production calling conventions, boundary values and supported tagged returns against reviewed expectations.
- [ ] Reject an unsupported interface explicitly and leave no partial library.
