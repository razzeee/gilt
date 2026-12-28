# 01: Import a versioned output service

**What to build:** Run a minimal native program with an explicit output import. Reject undeclared effects in pure contexts. Keep old commands and independent edition 1 sources working.

**Requirements:** REQ-modules, REQ-effects

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] Run a minimal native output program with its declared library version. Retain legacy output and independent edition 1 sources.
- [ ] Reject an undeclared output call and any attempt to invoke it from pure contracts, proof queries or pure examples.
