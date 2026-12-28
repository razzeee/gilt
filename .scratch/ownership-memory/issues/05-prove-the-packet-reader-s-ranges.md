# 05: Prove the packet reader's ranges

**What to build:** Prove bounds and separation for either input. Preserve runtime guards, reject changed selection under review and replay a bad split.

**Requirements:** REQ-proof

**Blocked by:** 04: Check overlapping selected views

**Status:** ready-for-agent

- [ ] Prove the guarded split for both input choices and check the emitted program retains range checks.
- [ ] Changing the owner selection fails the original review. A separately reviewed unsafe split yields a replayable numeric witness.
