# 11: Publish verified packages and documentation

**What to build:** Publish a complete verified release and its documentation together through `gilt package publish` in an authorized local store.
**Requirements:** REQ-release, REQ-evidence, REQ-uncertain, REQ-publish
**Blocked by:** 05: Automatically bump package versions; 09: Show documentation version history; 10: Check documentation before release
**Status:** ready-for-agent

- [ ] Release a discount API accepting percentages through 50 at 1.0.0, widen to 100 at 1.1.0, then narrow to 30. Reject 1.1.1 and accept 2.0.0.
- [ ] Recheck the latest trusted release, version floor, evidence and docs at publication. Reject unauthorized writes, stale comparisons, reused versions, altered inputs, incomplete proofs and invalid docs.
- [ ] Interrupt publication and confirm readers see only complete releases with matching source, API, evidence and documentation.
