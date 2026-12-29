# 18: Activate and roll back trials

**What to build:** Support verified extraction and versioned user prefixes. Smoke-test privately before an explicit atomic activation. Serialize switches and support rollback and selective removal.
**Requirements:** REQ-install, REQ-attest
**Blocked by:** 17: Verify release identity offline
**Status:** ready-for-agent

- [ ] Install two versions offline without administrator rights. Confirm the default stays unchanged until selection. Switch, roll back and compare project, contract and unrelated installation digests.
- [ ] Reject path escapes, unexpected links, collisions, incompatible hosts and insufficient space. Race and interrupt activations. Require one intact active version and separate incompatible caches.
