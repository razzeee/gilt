# 22: Publish multiple targets

**What to build:** Let users publish a requested group of artifacts together after all required checks pass.

**Requirements:** REQ-validation, REQ-targets, REQ-driver

**Blocked by:** 15: Build a native executable; 19: Run JavaScript output; 20: Run Wasm output; 21: Check emitted code

**Status:** ready-for-agent

- [ ] Run a supported multi-target build and check evidence separately for each artifact.
- [ ] Force a later target to fail after an earlier success. Verify no partial release or overwritten output remains.
- [ ] Require an unavailable or unsupported translation check for one target and confirm it blocks the entire group.
