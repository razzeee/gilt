# 15: Build a native executable

**What to build:** Let users publish and run a native C build only after its required checks succeed.

**Requirements:** REQ-targets, REQ-replay, REQ-driver

**Blocked by:** 11: Prove a single file; 14: Replay Boolean certificates

**Status:** ready-for-agent

- [ ] Execute the published program against independent boundary results. Check the build report for distinct proof, replay, execution and translation outcomes.
- [ ] Require fresh replay when production does. Reject stale evidence and an expired replay budget without publishing output.
- [ ] Test a missing compiler and interrupted publication. Preserve existing output and remove incomplete artifacts.
