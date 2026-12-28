# 38: Verify installed sensor readings

**What to build:** Prove and run the f32 threshold after installation. Detect a removed finite guard and report unsupported operations precisely.

**Requirements:** REQ-standalone, REQ-float-proof, REQ-float-targets

**Blocked by:** 30: Prove a rounded f32 threshold

**Status:** ready-for-agent

- [ ] The installed compiler proves and runs the binary32 policy on independent threshold vectors.
- [ ] Removing the finite guard fails under the original review. Unsupported operations identify their source and block required proof.
