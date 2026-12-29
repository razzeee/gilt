# 10: Recover from interrupted upgrades

**What to build:** Inject failures around each activation step, compete for activation and exhaust disk space. Confirm exactly one working active compiler and unchanged user files.

**Requirements:** REQ-upgrade

**Blocked by:** 09: Activate and roll back a second version

**Status:** done

- [x] Interrupt each activation phase and simulate low disk space. Exactly one complete selected compiler remains runnable.
- [x] Race two activations and check serialized results and unchanged project and review digests.
