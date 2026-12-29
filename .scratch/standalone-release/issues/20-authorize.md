# 20: Gate the release tag

**What to build:** Evaluate release checks against one revision and artifact set before signing or publication. Exercise protected tag and retry decisions with local events.
**Requirements:** REQ-tag, REQ-gates, REQ-budget, REQ-review, REQ-bytes, REQ-host, REQ-ci
**Blocked by:** 11: Separate reference checks; 12: Compare current Split workloads; 15: Enforce redistribution review; 16: Compare clean builds; 19: Qualify the trial host
**Status:** ready-for-agent

- [ ] Require an authorized maintainer, protected tag equal to `v` plus `VERSION`, `main` ancestry and all required evidence for those bytes. Reject missing checks, moved tags and overrides.
- [ ] Reject incorrect proofs, regressions and silent fallback even with an exception. Test alpha-only exceptions, confirmed budget warnings, stable blocks and inconclusive runs without performance claims.
- [ ] Retry only infrastructure failures on the same immutable tag and inputs. Require a new version for source changes. Record actual protection settings and maintainer authorization as external gates.
