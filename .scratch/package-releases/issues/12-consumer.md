# 12: Verify dependency upgrades against consumers

**What to build:** Let a consumer check a proposed release against its locked version using local release fixtures and fixed trusted consumer requirements.
**Requirements:** REQ-consumer
**Blocked by:** 02: Capture immutable release baselines; 04: Detect behavioral compatibility changes
**Status:** ready-for-agent

- [ ] Check two consumers of the same major release. One stays within the new input range and one calls with a removed input.
- [ ] Identify affected calls and distinguish existing failures, upgrade failures and incomplete coverage. Limit success claims to the checked project and scope.
- [ ] Confirm the check leaves dependency selections, trusted requirements and the package classification unchanged.
